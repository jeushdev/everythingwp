#!/bin/sh
# everythingwp server script, version 1
#
# Collects a few numbers about a WordPress site from the server it runs on. It only reads.
# It doesn't load WordPress, its plugins or its theme, and it changes no file and no setting.
# It prints counts and sizes, never passwords, names, addresses of people or log text.
#
#   sh everythingwp-server.sh [folder that holds wp-config.php] > server.txt
#
# Then, on your own computer:
#
#   everythingwp audit example.com --server server.txt

LC_ALL=C
export LC_ALL
WP_CLI_DISABLE_AUTO_CHECK_UPDATE=1
export WP_CLI_DISABLE_AUTO_CHECK_UPDATE

say() { printf '%s=%s\n' "$1" "$2"; }
note() { printf 'note=%s\n' "$1"; }

echo 'everythingwp-server 1'

# --- Where WordPress is -------------------------------------------------------------------
folder=$1
if [ -n "$folder" ]; then
	# shellcheck disable=SC2088
	case $folder in "~/"*) folder=$HOME/${folder#"~/"} ;; esac
	if [ ! -d "$folder/wp-includes" ]; then
		echo 'stop=no-wordpress-there'
		exit 0
	fi
else
	# Only root may look in other people's folders. On shared hosting they are the neighbours'.
	others=
	[ "$(id -u)" = 0 ] && others='/home/*/public_html /home/*/htdocs /var/www/vhosts/*/httpdocs'
	# shellcheck disable=SC2086
	found=$(for d in "$PWD" "$HOME" "$HOME"/public_html "$HOME"/www "$HOME"/htdocs "$HOME"/httpdocs \
		"$HOME"/public_html/* "$HOME"/* "$HOME"/domains/*/public_html "$HOME"/webapps/* "$HOME"/sites/*/files \
		/var/www/html /var/www/html/* /var/www/* /var/www/*/htdocs /var/www/*/public_html /srv/www/* $others; do
		[ -f "$d/wp-includes/version.php" ] && (cd "$d" 2>/dev/null && pwd -P)
	done | sort -u | head -20)
	count=$(printf '%s' "$found" | grep -c .)
	if [ "$count" -gt 1 ]; then
		echo 'stop=several-sites'
		printf '%s\n' "$found" | sed 's/^/folder=/'
		exit 0
	fi
	folder=$found
fi

# --- The server ---------------------------------------------------------------------------
cores=$(getconf _NPROCESSORS_ONLN 2>/dev/null || nproc 2>/dev/null)
[ -n "$cores" ] && say cores "$cores"
[ -r /proc/loadavg ] && say load5 "$(cut -d ' ' -f 2 /proc/loadavg)"
if [ -r /proc/meminfo ]; then
	say memory_total_kb "$(awk '/^MemTotal:/ { print $2 }' /proc/meminfo)"
	say memory_free_kb "$(awk '/^MemAvailable:/ { print $2 }' /proc/meminfo)"
fi
say disk_free_kb "$(df -Pk "${folder:-$HOME}" 2>/dev/null | awk 'NR == 2 { print $4 }')"

if [ -z "$folder" ]; then
	note no-wordpress-found
	echo 'end=1'
	exit 0
fi

# --- The PHP error log: how many lines, and how often the most common one repeats ----------
log=
old=
for f in "$folder/error_log" "$folder/wp-content/debug.log" "$HOME/logs/error_log" "$HOME/logs/php_error.log"; do
	[ -r "$f" ] || continue
	old=$f
	# Only a log that was written to in the last seven days.
	if [ -n "$(find "$f" -mtime -7 2>/dev/null)" ]; then
		log=$f
		break
	fi
done
if [ -n "$log" ]; then
	days=
	for n in 0 1 2 3 4 5 6 7; do
		day=$(date -d "$n days ago" +%d-%b-%Y 2>/dev/null) && days="$days $day"
	done
	tail -c 500000 "$log" 2>/dev/null | awk -v days="$days" '
		BEGIN { some = split(days, d, " ") }
		/PHP (Fatal error|Parse error|Warning|Notice|Deprecated|Recoverable)/ {
			if (some) {
				recent = 0
				for (i in d) if (index(substr($0, 1, 40), d[i])) recent = 1
				if (!recent) next
			}
			total++
			sub(/^\[[^]]*\] */, "")
			gsub(/[0-9]+/, "0")
			seen[substr($0, 1, 200)]++
		}
		END {
			for (line in seen) if (most < seen[line]) most = seen[line]
			printf "php_errors=%d\nphp_errors_repeated=%d\n", total, most
		}'
elif [ -n "$old" ]; then
	say php_errors 0
else
	note no-php-log
fi

# --- WordPress: its version from a file, the rest from its database through WP-CLI ----------
say wp_version "$(sed -n "s/^\$wp_version *= *'\([0-9][0-9A-Za-z.-]*\)'.*/\1/p" "$folder/wp-includes/version.php" | head -n 1)"

# Runs as the site's own user. Only reads: every database command below is a SELECT.
part=$(
	cat <<'PART'
ask() { "$EWP_TOOL" --path="$EWP_FOLDER" --skip-plugins --skip-themes --skip-packages "$@" 2>/dev/null </dev/null; }
sql() { ask db query "$1" --skip-column-names --batch; }
prefix=$(ask config get table_prefix)
case $prefix in "" | *[!A-Za-z0-9_]*) echo note=no-database; exit 0 ;; esac
option() { sql "SELECT option_value FROM ${prefix}options WHERE option_name = '$1' LIMIT 1"; }
home=$(option home)
[ -n "$home" ] || { echo note=no-database; exit 0; }
printf "site=%s\n" "$home"
printf "database_bytes=%s\n" "$(sql "SELECT SUM(data_length + index_length) FROM information_schema.tables WHERE table_schema = DATABASE()")"
printf "autoload_bytes=%s\n" "$(sql "SELECT SUM(LENGTH(option_value)) FROM ${prefix}options WHERE autoload IN ('yes', 'on', 'auto', 'auto-on')")"
printf "revisions=%s\n" "$(sql "SELECT COUNT(*) FROM ${prefix}posts WHERE post_type = 'revision'")"
printf "expired=%s\n" "$(sql "SELECT COUNT(*) FROM ${prefix}options WHERE (option_name LIKE '\_transient\_timeout\_%' OR option_name LIKE '\_site\_transient\_timeout\_%') AND option_value + 0 < UNIX_TIMESTAMP()")"
# These hold lists that WordPress saved itself. PHP only counts them, and may not build objects.
count='
$in = stream_get_contents(STDIN);
$get = function ($i) use ($in) {
	$v = json_decode($in, true)[$i] ?? "";
	return @unserialize(base64_decode($v), array("allowed_classes" => array("stdClass")));
};
$on = $get(0); $plugins = $get(1); $themes = $get(2); $core = $get(3);
# The saved lists can be days old. The plugin folder itself says which plugins are there.
$here = getenv("EWP_FOLDER") . "/wp-content/plugins/";
$all = array();
foreach (array_merge((array) glob($here . "*.php"), (array) glob($here . "*/*.php")) as $file) {
	if (stripos((string) @file_get_contents($file, false, null, 0, 8192), "Plugin Name:") !== false) $all[] = substr($file, strlen($here));
}
$fresh = function ($list) { return isset($list->last_checked) && time() - 3 * 86400 < $list->last_checked; };
$network = getenv("EWP_NETWORK") !== "0";
if (is_array($on) && $all && !$network) {
	echo "plugins_active=", count(array_intersect($on, $all)), "\n";
	echo "plugins_inactive=", count(array_diff($all, $on)), "\n";
	if ($fresh($plugins)) echo "plugins_outdated=", count(array_intersect(array_keys((array) ($plugins->response ?? array())), $all)), "\n";
}
if ($fresh($themes)) echo "themes_outdated=", count((array) ($themes->response ?? array())), "\n";
$first = $core->updates[0] ?? null;
if ($fresh($core) && isset($first->response, $core->version_checked)) {
	echo "wp_latest=", $first->response === "latest" ? "yes" : "no", "\n", "wp_checked=", $core->version_checked, "\n";
}
'
encoded() { sql "SELECT TO_BASE64(option_value) FROM ${prefix}options WHERE option_name = '$1' LIMIT 1" | sed 's/\\n//g' | tr -d '\n\r '; }
# In a network of sites, plugins can also be switched on for all of them at once.
EWP_NETWORK=$(sql "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = '${prefix}blogs'")
export EWP_NETWORK
printf '["%s","%s","%s","%s"]' "$(encoded active_plugins)" "$(encoded _site_transient_update_plugins)" \
	"$(encoded _site_transient_update_themes)" "$(encoded _site_transient_update_core)" |
	php -d display_errors=0 -r "$count" 2>/dev/null
PART
)
EWP_FOLDER=$folder
# Another user may look for programs in fewer places, so name the full path.
EWP_TOOL=$(command -v wp 2>/dev/null)
export EWP_FOLDER EWP_TOOL
if [ -z "$EWP_TOOL" ]; then
	note no-wp-cli
elif [ "$(id -u)" != 0 ]; then
	sh -c "$part"
else
	# WP-CLI reads wp-config.php, which is the site's own code, so never do that as root.
	owner=
	for f in "$folder/wp-config.php" "$folder/wp-content" "$folder/wp-content/uploads"; do
		[ -e "$f" ] || continue
		# shellcheck disable=SC2012
		owner=$(ls -ld "$f" | awk '{ print $3 }')
		[ "$owner" != root ] && break
	done
	if [ -z "$owner" ] || [ "$owner" = root ]; then
		note root
	else
		su -s /bin/sh "$owner" -c "$part"
	fi
fi
echo 'end=1'

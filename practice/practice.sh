#!/usr/bin/env bash
# Practice site: a throwaway WordPress with faults you can switch on and off.
# Linux only. Needs root (use a container or a spare machine), nginx, php-fpm,
# php-mysql, mariadb-server and curl. Nothing here is part of the released program.
#
#   practice.sh setup 7.2 8082     install WordPress 7.2 on http://127.0.0.1:8082
#   practice.sh on  slow_php 8082  switch a fault on
#   practice.sh off slow_php 8082  switch it off
#   practice.sh off all 8082       back to the healthy site
#   practice.sh list               show every fault
#   practice.sh start              start the services again after a restart
#
# HTTPS runs 1000 ports higher. Trust it with SSL_CERT_FILE=$EWP_LAB/cert.pem.
set -euo pipefail

LAB="${EWP_LAB:-/opt/everythingwp-practice}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PHP_FAULTS="slow_php head_scripts big_images phone_images lazy_main_image autoload debug late_cron low_memory old_plugins inactive_plugins hostile_text open_signup many_requests design"
NGINX_FAULTS="no_page_cache no_compression no_browser_cache redirects firewall slow_static"

say() { printf '%s\n' "$*" >&2; }
site() { echo "$LAB/site-$1"; }
wp() { local s; s="$(site "$1")"; shift; php "$LAB/wp-cli.phar" --allow-root --path="$s/www" "$@"; }
# WP-CLI without our fault plugin's slow parts
is_in() { [[ " $2 " == *" $1 "* ]]; }

start() {
  mkdir -p /run/php /run/mysqld && chown mysql:mysql /run/mysqld
  pgrep -x mariadbd >/dev/null || { (setsid mariadbd --user=mysql >"$LAB/mariadb.log" 2>&1 &); for _ in $(seq 100); do mysqladmin ping >/dev/null 2>&1 && break; sleep .2; done; }
  mysqladmin ping >/dev/null 2>&1 || { say "The database didn't start:"; tail -n 20 "$LAB/mariadb.log" >&2; exit 1; }
  pgrep -f "php-fpm: master.*$LAB" >/dev/null || "$(compgen -c php-fpm | sort -V | tail -1)" -y "$LAB/fpm.conf" -c "$LAB/php.ini" -D
  if pgrep -f "nginx: master.*$LAB" >/dev/null; then nginx -c "$LAB/nginx.conf" -s reload; else nginx -c "$LAB/nginx.conf"; fi
}

base_config() {
  mkdir -p "$LAB/conf.d" "$LAB/cache"
  [ -f "$LAB/wp-cli.phar" ] || curl -fsSL -o "$LAB/wp-cli.phar" https://github.com/wp-cli/wp-cli/releases/download/v2.12.0/wp-cli-2.12.0.phar
  [ -f "$LAB/cert.pem" ] || openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 3650 -subj "/CN=everythingwp practice" -addext "basicConstraints=critical,CA:FALSE" -addext "subjectAltName=IP:127.0.0.1,DNS:localhost" -keyout "$LAB/key.pem" -out "$LAB/cert.pem" 2>/dev/null
  cat > "$LAB/php.ini" <<EOF
memory_limit = 256M
max_input_vars = 3000
upload_max_filesize = 32M
post_max_size = 32M
opcache.enable = 1
error_log = $LAB/php-error.log
log_errors = On
EOF
  cat > "$LAB/fpm.conf" <<EOF
[global]
error_log = $LAB/fpm.log
pid = $LAB/fpm.pid
[www]
user = www-data
group = www-data
listen = $LAB/fpm.sock
listen.owner = www-data
pm = static
pm.max_children = 8
clear_env = no
EOF
  cat > "$LAB/nginx.conf" <<EOF
user www-data;
pid $LAB/nginx.pid;
error_log $LAB/nginx.log;
worker_processes 2;
events { worker_connections 256; }
http {
  include /etc/nginx/mime.types;
  access_log off;
  client_max_body_size 32m;
  fastcgi_cache_path $LAB/cache levels=1:2 keys_zone=pages:10m;
  include $LAB/conf.d/*.conf;
}
EOF
}

write_nginx() {
  local port=$1 s faults; s="$(site "$port")"; faults="$(cat "$s/nginx-faults" 2>/dev/null || true)"
  local gzip="gzip on; gzip_vary on; gzip_types text/css application/javascript text/javascript application/json image/svg+xml;"
  local expires='expires 1y; add_header Cache-Control "public, immutable";'
  local cache='fastcgi_cache pages; fastcgi_cache_key "$scheme$http_host$request_uri"; fastcgi_cache_valid 200 10m; fastcgi_cache_bypass $skip; fastcgi_no_cache $skip; fastcgi_ignore_headers Cache-Control Expires Set-Cookie; add_header X-Cache $upstream_cache_status;'
  local extra="" wall="" static=""
  is_in no_compression "$faults" && gzip="gzip off;"
  is_in no_browser_cache "$faults" && expires=""
  is_in no_page_cache "$faults" && cache=""
  is_in redirects "$faults" && extra='location = /start { return 301 /start-2; } location = /start-2 { return 302 /start-3; } location = /start-3 { return 301 /; }'
  is_in firewall "$faults" && wall='if ($http_user_agent !~ "^WordPress") { return 403 "<html><title>Just a moment...</title><body>Checking your browser</body></html>"; }'
  is_in slow_static "$faults" && static='limit_rate 60k;'
  cat > "$LAB/conf.d/$port.conf" <<EOF
server {
  listen 127.0.0.1:$port;
  listen 127.0.0.1:$((port + 1000)) ssl;
  ssl_certificate $LAB/cert.pem;
  ssl_certificate_key $LAB/key.pem;
  server_name _;
  root $s/www;
  index index.php;
  $gzip
  $wall
  set \$skip 0;
  if (\$query_string != "") { set \$skip 1; }
  if (\$request_method != GET) { set \$skip 1; }
  if (\$http_cookie ~* "wordpress_logged_in") { set \$skip 1; }
  if (\$request_uri ~* "^/(wp-admin|wp-json|wp-login|wp-cron|cart)") { set \$skip 1; }
  $extra
  location / { try_files \$uri \$uri/ /index.php?\$args; }
  location ~* \.(css|js|jpg|jpeg|png|gif|webp|svg|woff2?)\$ { $expires $static try_files \$uri =404; }
  location ~ \.php\$ {
    include /etc/nginx/fastcgi_params;
    fastcgi_param SCRIPT_FILENAME \$document_root\$fastcgi_script_name;
    fastcgi_param HTTP_HOST \$http_host;
    fastcgi_pass unix:$LAB/fpm.sock;
    fastcgi_read_timeout 120s;
    $cache
  }
}
EOF
}

setup() {
  local version=$1 port=$2 s; s="$(site "$port")"
  base_config
  [ -f "$LAB/wp-$version.tgz" ] || curl -fsSL -o "$LAB/wp-$version.tgz" "https://codeload.github.com/WordPress/WordPress/tar.gz/refs/tags/$version"
  mkdir -p "$s/www"; tar xzf "$LAB/wp-$version.tgz" -C "$s/www" --strip-components=1
  rm -f "$s/nginx-faults"; write_nginx "$port"; start
  mysql -e "DROP DATABASE IF EXISTS ewp_$port; CREATE DATABASE ewp_$port; CREATE USER IF NOT EXISTS 'ewp'@'localhost' IDENTIFIED BY 'practice-only'; GRANT ALL ON \`ewp_%\`.* TO 'ewp'@'localhost';"
  rm -f "$s/www/wp-config.php"
  wp "$port" config create --dbname="ewp_$port" --dbuser=ewp --dbpass=practice-only --dbhost=localhost --skip-check --quiet --force --extra-php <<'PHP'
define( 'WP_ENVIRONMENT_TYPE', 'production' );
define( 'WP_MEMORY_LIMIT', '128M' );
define( 'DISABLE_WP_CRON', true );
// The same site answers on plain HTTP and, 1000 ports higher, on HTTPS.
if ( ! empty( $_SERVER['HTTP_HOST'] ) ) {
	$ewp_base = ( empty( $_SERVER['HTTPS'] ) ? 'http' : 'https' ) . '://' . $_SERVER['HTTP_HOST'];
	define( 'WP_HOME', $ewp_base );
	define( 'WP_SITEURL', $ewp_base );
}
PHP
  # The stock file guards WP_DEBUG with an if; drop it so the debug fault can set it.
  sed -i "/if ( ! defined( 'WP_DEBUG' ) )/,/^}/d" "$s/www/wp-config.php"
  wp "$port" core install --url="http://127.0.0.1:$port" --title="Riverside Bakery" --admin_user=practice --admin_password=practice-only --admin_email=owner@example.com --skip-email --quiet
  wp "$port" option update siteurl "http://127.0.0.1:$port" --quiet
  wp "$port" option update home "http://127.0.0.1:$port" --quiet
  mkdir -p "$s/www/wp-content/mu-plugins"
  cp "$HERE"/mu-plugins/*.php "$s/www/wp-content/mu-plugins/"
  cp -r "$HERE"/plugins/* "$s/www/wp-content/plugins/" 2>/dev/null || true
  wp "$port" eval-file "$HERE/seed.php" --quiet
  chown -R www-data:www-data "$s/www"
  say "WordPress $version is ready at http://127.0.0.1:$port (user practice, password practice-only)"
}

toggle() {
  local mode=$1 fault=$2 port=$3 s f; s="$(site "$port")"
  if [ "$fault" = all ]; then for f in $PHP_FAULTS $NGINX_FAULTS; do toggle_one "$mode" "$f" "$port"; done
  else is_in "$fault" "$PHP_FAULTS $NGINX_FAULTS" || { say "Unknown fault: $fault"; exit 2; }; toggle_one "$mode" "$fault" "$port"; fi
  write_nginx "$port"; rm -rf "${LAB:?}/cache/"*; nginx -c "$LAB/nginx.conf" -s reload; sleep .3
}
toggle_one() {
  local mode=$1 fault=$2 port=$3 s list; s="$(site "$port")"
  if is_in "$fault" "$NGINX_FAULTS"; then
    list="$(tr ' ' '\n' < <(cat "$s/nginx-faults" 2>/dev/null || true) | grep -vx "$fault" | tr '\n' ' ' || true)"
    [ "$mode" = on ] && list="$list$fault"; echo "$list" > "$s/nginx-faults"
  else wp "$port" eval "ewp_practice_toggle('$fault', $([ "$mode" = on ] && echo true || echo false));"; fi
}

case "${1:-}" in
  setup) setup "${2:?version}" "${3:?port}";;
  on|off) toggle "$1" "${2:?fault}" "${3:?port}";;
  list) printf '%s\n' $PHP_FAULTS $NGINX_FAULTS;;
  start) start;;
  *) sed -n '2,16p' "$0"; exit 2;;
esac

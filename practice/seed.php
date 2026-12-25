<?php
// Fills the practice site with photos, a cart page and a few posts.
$dir = WP_CONTENT_DIR . '/uploads/practice';
wp_mkdir_p( $dir );
mt_srand( 7 );
foreach ( array( 'large' => array( 1800, 1200, 92, 40 ), 'small' => array( 600, 400, 60, 0 ) ) as $size => $s ) {
	foreach ( range( 1, 4 ) as $n ) {
		$im = imagecreatetruecolor( $s[0], $s[1] );
		for ( $y = 0; $y < $s[1]; $y += 4 ) {
			for ( $x = 0; $x < $s[0]; $x += 4 ) {
				$j = $s[3] ? mt_rand( 0, $s[3] ) : 0;
				imagefilledrectangle( $im, $x, $y, $x + 3, $y + 3, imagecolorallocate( $im, 120 + $j + $n * 10, 90 + $j, 60 + $j ) );
			}
		}
		imagejpeg( $im, "$dir/$size-$n.jpg", $s[2] );
	}
}
foreach ( array( 'Cart', 'About us', 'Contact' ) as $title ) {
	wp_insert_post( array( 'post_type' => 'page', 'post_status' => 'publish', 'post_title' => $title, 'post_content' => '<p>Practice page.</p>' ) );
}
foreach ( range( 1, 6 ) as $n ) {
	$id = wp_insert_post( array( 'post_status' => 'publish', 'post_title' => "Bread note $n", 'post_content' => '<p>Practice post.</p>' ) );
	wp_update_post( array( 'ID' => $id, 'post_content' => '<p>Practice post, edited.</p>' ) );
}
set_transient( 'practice_old', 'x', 1 );
update_option( 'permalink_structure', '/%postname%/' );
flush_rewrite_rules();
require_once ABSPATH . 'wp-admin/includes/plugin.php';
activate_plugins( array( 'practice-gallery/practice-gallery.php', 'practice-forms/practice-forms.php' ) );
foreach ( array( 'hello.php', 'akismet/akismet.php' ) as $p ) {
	delete_plugins( array( $p ) );
}
foreach ( array_diff( array_keys( wp_get_themes() ), array( get_stylesheet() ) ) as $theme ) {
	delete_theme( $theme );
}

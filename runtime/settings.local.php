<?php

// Local defaults for mdev only. Leave DDEV and deployed environments alone.
if (is_file('/usr/local/bin/mdev-boot') && getenv('IS_DDEV_PROJECT') !== 'true') {
  $databases['default']['default'] = [
    'driver' => '@DRIVER@',
    'database' => '@DATABASE@',
    'username' => 'db',
    'password' => 'db',
    'host' => '127.0.0.1',
    'port' => '@PORT@',
    'prefix' => '',
  ];
  if (empty($settings['hash_salt'])) {
    $settings['hash_salt'] = '@SALT@';
  }
  if (empty($settings['config_sync_directory']) && is_dir(dirname(__DIR__, 3) . '/config/sync')) {
    $settings['config_sync_directory'] = '../config/sync';
  }
}

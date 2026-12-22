<?php
// Makes the sites it is sent and asks Pico for their pages, one after the other,
// each as a request of its own. ../README.md says how to run it.
require '/pico/vendor/autoload.php';
error_reporting(E_ALL & ~E_USER_DEPRECATED & ~E_WARNING & ~E_NOTICE & ~E_DEPRECATED);
$_SERVER['REQUEST_URI'] = '/';
$_SERVER['SCRIPT_NAME'] = '/index.php';

$answers = array();
$sites = json_decode(file_get_contents('php://stdin'), true);
foreach ($sites as $name => $files) {
    // The only place that can be written to.
    $root = '/tmp/yaml-sites-' . getmypid() . '/' . $name . '/';
    foreach (array('config', 'plugins', 'themes', 'content') as $folder) {
        mkdir($root . $folder, 0700, true);
    }
    foreach ($files as $file => $text) {
        if (!is_dir(dirname($root . $file))) {
            mkdir(dirname($root . $file), 0700, true);
        }
        file_put_contents($root . $file, $text);
    }
    foreach (array_keys($files) as $file) {
        if (preg_match('#^content/(.*)\.md$#', $file, $matches)) {
            $_SERVER['QUERY_STRING'] = $matches[1];
            $pico = new Pico($root, 'config/', 'plugins/', 'themes/');
            $answers[$name][$matches[1]] = $pico->run();
        }
    }
}
$flags = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT;
echo json_encode($answers, $flags), "\n";

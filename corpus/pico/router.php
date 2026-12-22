<?php
// Runs Pico for one of the sites in /sites. The harness names the site's theme
// in a header, and each theme has a site of its own.

$part = isset($_SERVER['HTTP_X_CORPUS_PART']) ? $_SERVER['HTTP_X_CORPUS_PART'] : '';
$part = $part === 'about' ? 'about' : 'page';
// So the harness knows that this answered, also after a fatal error.
header('X-Corpus: ' . $part);

require '/pico/vendor/autoload.php';

if ($part === 'about') {
    header('Content-Type: application/json');
    echo json_encode(array(
        'pico' => Pico::VERSION,
        'php' => PHP_VERSION,
        'twig' => Twig_Environment::VERSION,
        'url_rewriting' => getenv('PICO_URL_REWRITING') === '1',
        'timezone' => date_default_timezone_get(),
        'pico_deprecated' => class_exists('PicoDeprecated'),
    ));
    return;
}

$theme = isset($_SERVER['HTTP_X_CORPUS_THEME']) ? $_SERVER['HTTP_X_CORPUS_THEME'] : '';
$site = '/sites/' . $theme;
if (!preg_match('/^[A-Za-z0-9][A-Za-z0-9._-]*$/D', $theme) || !is_dir($site)) {
    http_response_code(500);
    echo 'There is no site for the theme "' . $theme . '"';
    return;
}

// As a web server would set these for an index.php in the site's folder. PHP's
// own server does not pass on the environment.
$_SERVER['SCRIPT_NAME'] = '/index.php';
$_SERVER['SCRIPT_FILENAME'] = $site . '/index.php';
$_SERVER['PICO_URL_REWRITING'] = getenv('PICO_URL_REWRITING');
unset($_SERVER['PATH_INFO']);

try {
    $pico = new Pico($site, 'config/', 'plugins/', 'themes/');
    echo $pico->run();
} catch (Throwable $e) {
    http_response_code(500);
    echo get_class($e) . ': ' . $e->getMessage();
}

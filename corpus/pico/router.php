<?php
// Runs Pico for one of the sites in /sites. The harness names the site's theme
// in a header, and each theme has a site of its own.

$part = isset($_SERVER['HTTP_X_CORPUS_PART']) ? $_SERVER['HTTP_X_CORPUS_PART'] : '';
$part = $part === 'about' ? 'about' : 'page';
// Until Pico has its turn, any failure is this router's own, and the harness
// stops at it. A theme can't be to blame.
header('X-Corpus: fault');

require '/pico/vendor/autoload.php';

if ($part === 'about') {
    // Pico loads the plugins that are named in this file, and no others.
    $file = '/pico/vendor/pico-plugin.php';
    $plugins = is_file($file) ? require $file : array();
    $deprecated = 'picocms/pico-deprecated';
    header('X-Corpus: about');
    header('Content-Type: application/json');
    echo json_encode(array(
        'pico' => Pico::VERSION,
        'php' => PHP_VERSION,
        'twig' => Twig_Environment::VERSION,
        'url_rewriting' => getenv('PICO_URL_REWRITING') === '1',
        'timezone' => date_default_timezone_get(),
        'pico_deprecated' => isset($plugins[$deprecated])
            ? ltrim(Composer\InstalledVersions::getPrettyVersion($deprecated), 'v')
            : null,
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

// From here on it is Pico, also after a fatal error.
header('X-Corpus: page');
try {
    $pico = new Pico($site, 'config/', 'plugins/', 'themes/');
    echo $pico->run();
} catch (Throwable $e) {
    // Pico sends the line for 404 itself, and only another line replaces it.
    header('HTTP/1.1 500 Internal Server Error', true, 500);
    echo get_class($e) . ': ' . $e->getMessage();
}

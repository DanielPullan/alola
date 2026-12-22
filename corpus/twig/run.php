<?php
// Renders the templates in cases.json with the real Twig and Pico's filters,
// and lists those which give something else than Alola's tests want. With
// --answers it prints what Twig gave for each, which is what twig.json holds.
// `cargo xtask twig-fuzz` sends other cases with --stdin.
//
//     docker compose -f corpus/docker-compose.yml run --rm --no-deps pico \
//         php /corpus/twig/run.php --answers > twig-new.json

require '/pico/vendor/autoload.php';

class CasesPico extends Pico
{
    public function variables()
    {
        return $this->getTwigVariables();
    }
}

$isFuzz = in_array('--stdin', $argv, true);
$data = json_decode(file_get_contents($isFuzz ? 'php://stdin' : __DIR__ . '/cases.json'), true);
if (!is_array($data)) {
    fwrite(STDERR, "cases.json can't be read\n");
    exit(2);
}

// The only place that can be written to.
$site = '/tmp/twig-cases';
foreach ($data['site'] as $name => $text) {
    $file = $site . '/' . $name;
    if (!is_dir(dirname($file))) {
        mkdir(dirname($file), 0700, true);
    }
    file_put_contents($file, $text);
}
foreach (array('config', 'plugins', 'assets') as $name) {
    if (!is_dir($site . '/' . $name)) {
        mkdir($site . '/' . $name);
    }
}

/** Pico after it has made the front page, for one setting of autoescape. */
function pico($site, $autoescape)
{
    $pico = new CasesPico($site, 'config/', 'plugins/', 'themes/');
    $pico->setConfig(array(
        'base_url' => 'http://x/',
        'rewrite_url' => true,
        'timezone' => 'UTC',
        'twig_config' => array('autoescape' => $autoescape ? 'html' : false),
    ));
    $pico->run();
    return $pico;
}

// Twig keeps what it made of a template under its source alone, so the same
// source can't be tried with both settings in one run.
$settings = array();
foreach ($data['cases'] as $case) {
    foreach ($case['files'] as $source) {
        if (isset($settings[$source]) && $settings[$source] !== $case['autoescape']) {
            fwrite(STDERR, "Both with and without autoescape: $source\n");
            exit(2);
        }
        $settings[$source] = $case['autoescape'];
    }
}

$picos = array(1 => pico($site, true), 0 => pico($site, false));
$onlyAnswers = $isFuzz || in_array('--answers', $argv, true);
$flags = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PARTIAL_OUTPUT_ON_ERROR;
$answers = array();
$wrong = 0;
foreach ($data['cases'] as $case) {
    $pico = $picos[$case['autoescape'] ? 1 : 0];
    $level = ob_get_level();
    $failed = false;
    try {
        // A fresh Twig for each, as its macros and blocks stay loaded.
        $twig = clone $pico->getTwig();
        $twig->setLoader(new Twig_Loader_Array($case['files']));
        // These still belong to the first Twig, with its loader.
        $twig->setLexer(new Twig_Lexer($twig));
        $twig->setParser(new Twig_Parser($twig));
        $twig->setCompiler(new Twig_Compiler($twig));
        $got = $twig->render($case['template'], $pico->variables() + $data['variables']);
    } catch (Throwable $e) {
        while (ob_get_level() > $level) {
            ob_end_clean();
        }
        $got = get_class($e) . ': ' . $e->getMessage();
        $failed = true;
    }
    $answers[] = array('files' => $case['files'], 'autoescape' => $case['autoescape'], 'twig' => $got)
        + ($isFuzz ? array('failed' => $failed) : array());
    if ($got !== $case['wanted'] && !$onlyAnswers) {
        $wrong++;
        echo json_encode($case['files'], $flags), $case['autoescape'] ? '' : ' (no autoescape)', "\n",
            '  want ', json_encode($case['wanted'], $flags), "\n",
            '  twig ', json_encode($got, $flags), "\n";
    }
}
if ($onlyAnswers) {
    echo json_encode(array(
        'about' => 'What Twig ' . Twig_Environment::VERSION . ' printed on PHP ' . PHP_VERSION
            . ' for the templates in cases.json, in their order. Made by run.php.',
        'answers' => $answers,
    ), $flags | JSON_PRETTY_PRINT), "\n";
    exit(0);
}
echo count($data['cases']), ' cases, ', $wrong, ' differ. Twig ', Twig_Environment::VERSION,
    ', PHP ', PHP_VERSION, "\n";
exit($wrong ? 1 : 0);

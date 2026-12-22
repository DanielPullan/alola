<?php
// Prints what Pico's Markdown gives for the texts on its standard input.
//
//     docker compose -f corpus/docker-compose.yml run --rm --no-deps -T pico \
//         php /corpus/markdown/run.php < corpus/markdown/cases.json > pico-new.json
//
// With the word `plain` it reads and prints plain.json: each text with what
// Parsedown alone makes of it, for each of its settings. With `extra` it does so
// for extra.json, with Parsedown Extra. `cargo xtask markdown-fuzz` uses this file
// as well.

require '/pico/vendor/autoload.php';

function pico_html($text, array $changes)
{
    // As Pico::getParsedown() sets it up.
    $options = $changes + array(
        'extra' => true,
        'breaks' => false,
        'escape' => false,
        'auto_urls' => true,
        'single_line' => false,
    );
    $parser = $options['extra'] ? new ParsedownExtra() : new Parsedown();
    $parser->setBreaksEnabled($options['breaks']);
    $parser->setMarkupEscaped($options['escape']);
    $parser->setUrlsLinked($options['auto_urls']);
    // Some cases are more than one text, for the one parser that Pico has for a
    // request. The first is that of the page, and never a single line.
    $answers = array();
    foreach (explode("\x1e", $text) as $at => $part) {
        $single = $options['single_line'] && ($at > 0 || strpos($text, "\x1e") === false);
        try {
            $answers[] = $single ? @$parser->line($part) : @$parser->text($part);
        } catch (Throwable $e) {
            // Pico shows no page then.
            return '(fatal)';
        }
    }
    return implode("\x1e", $answers);
}

$settings = array(
    'usual' => array(),
    'breaks' => array('breaks' => true),
    'escape' => array('escape' => true),
    'auto_urls off' => array('auto_urls' => false),
    'single_line' => array('single_line' => true),
);
$answers = array();
foreach (json_decode(stream_get_contents(STDIN), true) as $name => $case) {
    if (isset($argv[1]) && in_array($argv[1], array('plain', 'extra'))) {
        $answers[$name] = array('md' => $case['md'], 'html' => array());
        foreach ($settings as $setting => $changes) {
            $changes['extra'] = $argv[1] === 'extra';
            $answers[$name]['html'][$setting] = pico_html($case['md'], $changes);
        }
    } else {
        $answers[$name] = pico_html($case['md'], $case['opts']);
    }
}
echo json_encode($answers, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";

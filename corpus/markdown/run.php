<?php
// Makes pico.json: what Pico's Markdown gives for the texts in cases.json.
//
//     docker compose -f corpus/docker-compose.yml run --rm --no-deps pico \
//         php /corpus/markdown/run.php > pico-new.json

require '/pico/vendor/autoload.php';

$answers = array();
foreach (json_decode(file_get_contents(__DIR__ . '/cases.json'), true) as $name => $case) {
    // As Pico::getParsedown() sets it up.
    $options = $case['opts'] + array(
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
    $answers[$name] = $options['single_line'] ? @$parser->line($case['md']) : @$parser->text($case['md']);
}
echo json_encode($answers, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";

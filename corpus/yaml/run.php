<?php
// Reads the texts it is sent as Pico reads settings and front matter, with
// Symfony YAML 2.8.52. ../README.md says how to run it. Of a list of texts, all
// are read by one parser, as Pico reads its files, and the last one's answer
// counts.
require '/pico/vendor/autoload.php';
error_reporting(E_ALL & ~E_USER_DEPRECATED & ~E_WARNING & ~E_NOTICE & ~E_DEPRECATED);
date_default_timezone_set('Europe/London');
$flags = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PARTIAL_OUTPUT_ON_ERROR;

// JSON has no endless numbers. PHP prints them so.
function printable($value)
{
    if (is_array($value)) {
        return array_map('printable', $value);
    }
    return is_float($value) && is_infinite($value) ? (string) $value : $value;
}

$answers = array();
foreach (json_decode(file_get_contents('php://stdin')) as $text) {
    try {
        $parser = new Symfony\Component\Yaml\Parser();
        $files = (array) $text;
        $last = array_pop($files);
        foreach ($files as $file) {
            try {
                $parser->parse($file);
            } catch (Throwable $e) {
            }
        }
        $answer = array('value' => printable($parser->parse($last)));
        if (json_encode($answer) === false) {
            $answer = array('error' => json_last_error_msg());
        }
    } catch (Throwable $e) {
        $answer = array('error' => $e->getMessage());
    }
    $answers[] = json_encode(array('yaml' => $text) + $answer, $flags);
}
echo "[\n", implode(",\n", $answers), "\n]\n";

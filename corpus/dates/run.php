<?php
// Asks PHP's `strtotime` about the texts it is sent, at two moments that have
// nothing in common. If the answers differ, the date moves with the clock.
// ../README.md says how to run it.
$zone = getenv('ZONE') ?: 'Europe/London';
date_default_timezone_set($zone);
$moments = array(strtotime('2026-12-22 15:04:05'), strtotime('2031-05-17 08:09:10'));
$answers = array();
foreach (json_decode(file_get_contents('php://stdin')) as $text) {
    $times = array();
    foreach ($moments as $now) {
        $time = strtotime($text, $now);
        $times[] = $time === false ? null : $time;
    }
    $answers[] = array($text, $times[0], $times[1]);
}
$flags = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE;
echo "{\n\"php\": \"", PHP_VERSION, "\",\n\"zone\": \"", $zone, "\",\n\"moments\": ", json_encode($moments), ",\n\"answers\": [\n";
foreach ($answers as $at => $answer) {
    echo json_encode($answer, $flags), $at + 1 < count($answers) ? ",\n" : "\n";
}
echo "]\n}\n";

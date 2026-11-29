<?php
// An agent session over `mailroom mcp`, the stdio bridge an agent starts as its MCP server.
//   php agent.php <mailroom binary> <url> <inbox>
// Starts wait_for_message before the app sends a sign-in code, then reads it with get_code.
// Prints the code the agent read and the code the app sent; exits 1 when they differ.
[$script, $bin, $url, $inbox] = $argv;
$process = proc_open([$bin, 'mcp', '--url', $url], [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => STDERR], $pipes);
$send = fn (array $message) => fwrite($pipes[0], json_encode($message)."\n");
$answers = [];
$answer = function (int $id) use (&$answers, $pipes) {
    while (! isset($answers[$id])) {
        $line = fgets($pipes[1]);
        if ($line === false) {
            fwrite(STDERR, "the bridge closed\n");
            exit(1);
        }
        $message = json_decode($line, true);
        if (isset($message['id'])) {
            $answers[$message['id']] = $message;
        }
    }
    return $answers[$id];
};

$send(['jsonrpc' => '2.0', 'id' => 1, 'method' => 'initialize', 'params' => [
    'protocolVersion' => '2025-06-18', 'capabilities' => new stdClass, 'clientInfo' => ['name' => 'journey-agent', 'version' => '1'],
]]);
$init = $answer(1);
$send(['jsonrpc' => '2.0', 'method' => 'notifications/initialized']);
$send(['jsonrpc' => '2.0', 'id' => 2, 'method' => 'tools/list']);
$tools = array_column($answer(2)['result']['tools'], 'name');
echo 'protocol ', $init['result']['protocolVersion'], ', tools: ', implode(' ', $tools), "\n";

$send(['jsonrpc' => '2.0', 'id' => 3, 'method' => 'tools/call', 'params' => [
    'name' => 'wait_for_message', 'arguments' => ['inbox' => $inbox, 'extract' => 'code', 'timeout_seconds' => 20],
]]);
usleep(300_000);
$sent = trim(shell_exec(PHP_BINARY.' '.escapeshellarg(__DIR__.'/send.php').' '.escapeshellarg($inbox).' code agent@example.com'));
$waited = $answer(3)['result'];
$send(['jsonrpc' => '2.0', 'id' => 4, 'method' => 'tools/call', 'params' => [
    'name' => 'get_code', 'arguments' => ['id' => 'latest', 'inbox' => $inbox],
]]);
$code = $answer(4)['result'];
fclose($pipes[0]);
proc_close($process);

$fromWait = $waited['structuredContent']['code'] ?? null;
$fromGet = $code['structuredContent']['code'] ?? null;
echo "app sent {$sent}, wait_for_message read {$fromWait}, get_code read {$fromGet}\n";
exit($sent !== '' && $fromWait === $sent && $fromGet === $sent && empty($waited['isError']) ? 0 : 1);

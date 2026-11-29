<?php
// A Laravel-style app mailer: Symfony Mailer with the DSN Laravel builds from
// MAIL_MAILER=smtp, MAIL_HOST, MAIL_PORT, MAIL_USERNAME and MAIL_PASSWORD.
//   php send.php <username> <reset|code> <to> [code]
// Prints what it sent; exits 1 with the transport error when the server refuses.
require __DIR__.'/vendor/autoload.php';

use Symfony\Component\Mailer\Mailer;
use Symfony\Component\Mailer\Transport;
use Symfony\Component\Mime\Address;
use Symfony\Component\Mime\Email;

[$script, $username, $kind, $to] = $argv + [null, 'shop', 'reset', 'ada@example.com'];
$host = getenv('MAIL_HOST') ?: '127.0.0.1';
$port = getenv('MAIL_PORT') ?: '1025';
$transport = Transport::fromDsn("smtp://{$username}:secret@{$host}:{$port}");
$mailer = new Mailer($transport);

$email = (new Email())->from(new Address('hello@shop.test', 'Shop'))->to($to);
if ($kind === 'reset') {
    // Laravel's ResetPassword notification: a 64 character token in a signed-looking URL.
    $token = bin2hex(random_bytes(32));
    $url = 'http://shop.test/reset-password/'.$token.'?email='.urlencode($to);
    $email->subject('Reset Password Notification')
        ->text("You are receiving this email because we received a password reset request for your account.\n\nReset Password: {$url}\n\nThis password reset link will expire in 60 minutes.\n\nIf you did not request a password reset, no further action is required.\n")
        ->html('<p>You are receiving this email because we received a password reset request for your account.</p>'
            .'<a href="'.htmlspecialchars($url).'" class="button button-primary">Reset Password</a>'
            .'<p>This password reset link will expire in 60 minutes.</p>'
            .'<p>If you did not request a password reset, no further action is required.</p>'
            .'<p>Regards,<br>Shop</p><p class="subcopy">If you\'re having trouble clicking the "Reset Password" button, copy and paste the URL below into your web browser: '
            .'<a href="'.htmlspecialchars($url).'">'.htmlspecialchars($url).'</a></p>');
    $sent = $url;
} else {
    $code = $argv[4] ?? (string) random_int(100000, 999999);
    $email->subject('Your sign-in code')
        ->text("Your sign-in code is {$code}.\n\nIt expires in 10 minutes.\n")
        ->html("<p>Your sign-in code is <strong>{$code}</strong>.</p><p>It expires in 10 minutes.</p>");
    $sent = $code;
}

try {
    $mailer->send($email);
} catch (\Throwable $error) {
    fwrite(STDERR, $error->getMessage()."\n");
    exit(1);
}
echo $sent, "\n";

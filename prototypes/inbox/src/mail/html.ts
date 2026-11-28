import type { Message } from './types'

const shell = (body: string, brand: string) => `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<style>
  body { margin:0; padding:0; background:#f3f4f6; font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif; color:#1f2937; -webkit-font-smoothing:antialiased; }
  a { color:#4338ca; }
</style></head>
<body>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:#f3f4f6;padding:40px 16px;">
<tr><td align="center">
  <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:520px;">
    <tr><td style="padding:0 4px 20px;">
      <table role="presentation" cellpadding="0" cellspacing="0"><tr>
        <td style="width:28px;height:28px;background:#111827;border-radius:7px;color:#fff;font-weight:700;font-size:15px;text-align:center;line-height:28px;">${brand.charAt(0)}</td>
        <td style="padding-left:10px;font-size:16px;font-weight:600;color:#111827;letter-spacing:-0.01em;">${brand}</td>
      </tr></table>
    </td></tr>
    <tr><td style="background:#ffffff;border:1px solid #e5e7eb;border-radius:12px;padding:36px 36px 32px;">
      ${body}
    </td></tr>
    <tr><td style="padding:20px 4px 0;font-size:12px;line-height:18px;color:#6b7280;">
      ${brand} GmbH · Mariahilfer Straße 1, 1060 Wien<br>
      You received this email because someone signed in to your ${brand} account.
      <a href="https://northwind.test/help" style="color:#6b7280;">Help center</a> ·
      <a href="https://northwind.test/privacy" style="color:#6b7280;">Privacy</a>
    </td></tr>
  </table>
</td></tr>
</table>
</body></html>`

/** The selected message's body: a sign-in code mail as a shop would send it. */
export const otpHtml = shell(
  `<h1 style="margin:0 0 12px;font-size:22px;line-height:30px;font-weight:650;color:#111827;letter-spacing:-0.01em;">Your sign-in code</h1>
   <p style="margin:0 0 24px;font-size:15px;line-height:24px;color:#374151;">Hi Priya, use this code to finish signing in to Northwind. It expires in 10 minutes.</p>
   <div style="background:#f3f4f6;border-radius:10px;padding:20px 0;text-align:center;font-size:34px;line-height:40px;font-weight:700;letter-spacing:0.32em;color:#111827;font-variant-numeric:tabular-nums;padding-left:0.32em;">482913</div>
   <p style="margin:24px 0 0;font-size:14px;line-height:22px;color:#4b5563;">On the same device? <a href="https://northwind.test/login/magic/7Qm2xK9a?expires=1764337264">Sign in with a link instead</a>.</p>
   <p style="margin:8px 0 0;font-size:14px;line-height:22px;color:#4b5563;">Requested from Safari on macOS near Vienna, Austria, at 14:31.</p>
   <p style="margin:8px 0 0;font-size:14px;line-height:22px;color:#4b5563;">Didn't try to sign in? <a href="https://northwind.test/account/security?ref=otp">Secure your account</a>.</p>`,
  'Northwind'
)

const escape = (value: string) =>
  value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

/** A plausible body for mock messages that do not carry their own HTML. */
export const htmlFor = (message: Message): string =>
  message.html ??
  shell(
    `<h1 style="margin:0 0 12px;font-size:20px;line-height:28px;font-weight:650;color:#111827;">${escape(message.subject)}</h1>
     <p style="margin:0;font-size:15px;line-height:24px;color:#374151;">${escape(message.snippet)}</p>`,
    message.from.name?.split(' ')[0] ?? 'Mailroom'
  )

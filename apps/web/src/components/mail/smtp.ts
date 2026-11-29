/**
 * Splits the server's bound SMTP address, such as `127.0.0.1:1025` or `[::1]:1025`, into what a
 * client types. A wildcard bind (`0.0.0.0`, `::`) is not an address a client can dial, so it
 * becomes the loopback address.
 */
export function smtpTarget(addr: string): { host: string; port: string } {
  const split = addr.lastIndexOf(':')
  const host = addr.slice(0, split).replace(/^\[(.*)\]$/, '$1')
  const port = addr.slice(split + 1)
  return { host: host === '0.0.0.0' || host === '::' ? '127.0.0.1' : host, port }
}

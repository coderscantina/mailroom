// Writes `.br` and `.gz` next to each text file in dist, for the server to send as is
// (decision 0001). A compressed copy that is not smaller is skipped.
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { brotliCompressSync, constants, gzipSync } from 'node:zlib'

const dist = new URL('../dist', import.meta.url).pathname
const compressible = /\.(html|js|mjs|css|svg|json|txt|map|webmanifest)$/

function* files(dir: string): Generator<string> {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) yield* files(path)
    else if (compressible.test(name)) yield path
  }
}

let written = 0
for (const path of files(dist)) {
  const source = readFileSync(path)
  const brotli = brotliCompressSync(source, {
    params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: source.length },
  })
  const gzip = gzipSync(source, { level: 9 })
  for (const [suffix, bytes] of [['.br', brotli], ['.gz', gzip]] as const) {
    if (bytes.length < source.length) {
      writeFileSync(path + suffix, bytes)
      written += 1
    }
  }
}
console.log(`precompressed ${written} files in dist`)

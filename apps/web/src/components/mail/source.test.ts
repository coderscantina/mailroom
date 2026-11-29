import { describe, expect, it } from 'vitest'

import { sourceLines } from './source'

describe('sourceLines', () => {
  it('tells message and part headers from bodies and boundaries', () => {
    const raw = [
      'Subject: Hi',
      'Content-Type: multipart/alternative;',
      ' boundary="b1"',
      '',
      '--b1',
      'Content-Type: text/plain',
      '',
      'Hello: not a header',
      '--b1--',
      'after',
    ].join('\r\n')
    expect(sourceLines(raw).map((line) => line.kind)).toEqual([
      'header',
      'header',
      'continuation',
      'body',
      'boundary',
      'header',
      'body',
      'body',
      'boundary',
      'body',
    ])
  })
})

import { describe, expect, it } from 'vitest'

import type { Code, Link } from '~/generated'

import { primaryFacts } from './extracted'

const link = (url: string, kind: Link['kind'], primary: boolean): Link => ({ url, text: '', source: 'html', kind, primary })
const code = (value: string, confidence: Code['confidence'], primary: boolean): Code => ({ value, confidence, primary })

describe('primaryFacts', () => {
  it('takes the primary code and link, not the first ones', () => {
    const links = [link('https://shop.test/', 'other', false), link('https://shop.test/reset/abc', 'reset', true)]
    const codes = [code('482913', 'high', true), code('7391', 'low', false)]
    expect(primaryFacts(links, codes)).toEqual({
      code: '482913',
      link: { url: 'https://shop.test/reset/abc', kind: 'reset' },
    })
  })

  it('leaves out what a message does not have', () => {
    expect(primaryFacts([link('https://shop.test/', 'other', false)], [])).toEqual({ code: null, link: null })
  })
})

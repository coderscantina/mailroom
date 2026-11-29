import { describe, expect, it } from 'vitest'

import type { HtmlCheck, LinkCheck, LinkCheckList } from '~/generated'

import { checkFacts } from './facts'

const html = (score: number): HtmlCheck => ({
  dataset_revision: 'cb8109c3',
  score,
  pass: score >= 75,
  features: 3,
  issues: [],
  clients: [],
})
const link = (ok: boolean): LinkCheck => ({ url: 'https://shop.test/', ok, status: ok ? 200 : 404, final_url: null, redirects: [], error: null, ms: 12 })
const checked = (...items: LinkCheck[]): LinkCheckList => ({ items, checked_at: '2026-11-29T12:00:00Z' })

describe('checkFacts', () => {
  it('passes quietly when the HTML passes and no checked link is broken', () => {
    expect(checkFacts(html(83), checked(link(true)))).toEqual({ failed: false, score: 83, broken: 0 })
  })

  it('fails on a low HTML score or a broken link', () => {
    expect(checkFacts(html(64), undefined)).toEqual({ failed: true, score: 64, broken: 0 })
    expect(checkFacts(html(90), checked(link(false), link(true)))).toEqual({ failed: true, score: 90, broken: 1 })
    expect(checkFacts(undefined, checked(link(false)))).toEqual({ failed: true, score: null, broken: 1 })
  })

  it('shows nothing before any check has a result', () => {
    expect(checkFacts(undefined, { items: [], checked_at: null })).toBeNull()
  })
})

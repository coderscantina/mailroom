import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'

const inbox = () => import('~/views/InboxView.vue')
const settings = () => import('~/views/InboxSettingsView.vue')

/** `/` is every inbox, `/inboxes/<name>` one. A message id opens the reader. */
const routes: RouteRecordRaw[] = [
  { path: '/', name: 'all', component: inbox },
  { path: '/messages/:message', name: 'all-message', component: inbox },
  { path: '/inboxes/:inbox', name: 'inbox', component: inbox },
  { path: '/inboxes/:inbox/settings', name: 'inbox-settings', component: settings },
  { path: '/inboxes/:inbox/messages/:message', name: 'inbox-message', component: inbox },
  { path: '/:path(.*)*', redirect: { name: 'all' } },
]

export const router = createRouter({ history: createWebHistory(), routes })

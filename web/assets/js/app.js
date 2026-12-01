// The app, once main.js has put the language in use: FinMotion, the moving icons, then who is signed in, then the first
// page.

import { motion } from '../finmotion/core/finmotion.js';
import { animateWithin } from '../finui/components/animated-icon/animated-icon.js';
import { get, setCsrf, setUnauthorizedHandler, setConfirmHandler } from './api.js';
import { askPassword } from './reauth.js';
import { state } from './state.js';
import { route, setLayouts, start, navigate } from './router.js';
import { shellContent, bareContent, resetShell } from './shell.js';
import { h, mount } from './dom.js';
import { errorState } from '../finui/components/error/error.js';
import { setupPage } from './pages/setup.js';
import { loginPage } from './pages/login.js';
import { accountPage } from './pages/account.js';
import { notFoundPage } from './pages/notfound.js';
import { activityPage } from './pages/activity.js';
import { settingsPage } from './pages/settings.js';
import { changelogPage } from './pages/changelog.js';
import { usersPage } from './pages/users.js';
import { permissionsPage } from './permissions.js';
import { signinsPage } from './pages/signins.js';
import { theClusterPage } from './pages/cluster.js';
import { clusterStacksPage } from './pages/cluster-stacks.js';
import { clusterNetworkPage } from './pages/cluster-network.js';
import { clusterDeployPage } from './pages/cluster-deploy.js';
import { clusterNodePage } from './pages/cluster-node.js';
import { clusterDockerPage } from './pages/cluster-docker.js';
import { terminalPage } from './pages/terminal.js';
import { clusterManagerPage } from './pages/cluster-manager.js';
import { integrationsPage } from './pages/integrations.js';
import { upgradesPage } from './pages/upgrades.js';
import { dashboardPage } from './pages/dashboard.js';
import { storagePage } from './pages/storage.js';
import { t } from './i18n.js';

motion();
animateWithin(document.body);

route('/setup', setupPage, { bare: true, title: t('routes.setup') });
route('/login', loginPage, { bare: true, title: t('routes.login') });
route('/dashboard', dashboardPage, { title: t('pages.dashboard.title') });
route('/cluster', theClusterPage, { title: t('nav.the_cluster') });
route('/cluster/stacks', clusterStacksPage, { title: t('nav.cluster_stacks') });
route('/storage', storagePage, { title: t('pages.storage.title') });
route('/cluster/stacks/new', clusterDeployPage, { title: t('pages.cluster_deploy.title') });
route('/cluster/stacks/:name/edit', clusterDeployPage, { title: (p) => t('pages.cluster_stacks.edit_title', { name: p.name }) });
route('/cluster/network', clusterNetworkPage, { title: t('nav.cluster_network') });
route('/cluster/nodes/:id', clusterNodePage, { title: t('pages.cluster_node.title') });
route('/cluster/nodes/:id/docker', clusterDockerPage, { title: t('pages.cluster_docker.title') });
route('/cluster/nodes/:id/shell', terminalPage, { title: t('pages.terminal.page_title') });
route('/cluster/managers/:id', clusterManagerPage, { title: t('pages.cluster_manager.title') });
route('/integrations', integrationsPage, { title: t('nav.integrations') });
route('/cluster/upgrades', upgradesPage, { title: t('nav.upgrades') });
route('/account', accountPage, { title: t('nav.account') });
route('/activity', activityPage, { title: t('nav.activity') });
route('/users', usersPage, { title: t('nav.users') });
route('/permissions', permissionsPage, { title: t('nav.permissions') });
route('/auth-log', signinsPage, { title: t('nav.auth_log') });
route('/settings', settingsPage, { title: t('nav.settings') });
route('/changelog', changelogPage, { title: t('nav.patch_notes') });
route('/404', notFoundPage, { title: t('routes.not_found') });

setLayouts({ shell: () => shellContent(), bare: () => bareContent() });

/** Who is signed in now, asked of the server; null when nobody is. */
export async function refreshMe() {
  try {
    const me = await get('/api/me', { quiet401: true });
    state.user = me.user;
    setCsrf(me.csrf);
  } catch (e) {
    if (e.status !== 401) throw e;
    state.user = null;
    setCsrf('');
  }
  resetShell();
}

setConfirmHandler(askPassword);

setUnauthorizedHandler(() => {
  if (!state.user) return;
  state.user = null;
  resetShell();
  navigate(location.pathname === '/' ? '/login' : '/login?next=' + encodeURIComponent(location.pathname + location.search), { replace: true });
});

async function boot() {
  try {
    state.status = await get('/api/status');
    if (state.status.configured) await refreshMe();
  } catch (e) {
    const root = document.getElementById('app');
    mount(root, h('div', { class: 'bare' }, h('div', { class: 'auth-card' }, errorState(e, () => location.reload()))));
    return;
  }
  start();
}

boot();

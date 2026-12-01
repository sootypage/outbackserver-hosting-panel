import type { ServerRouteDefinition } from 'shared';
import {
  faBoxArchive,
  faBriefcase,
  faCog,
  faDatabase,
  faEarthAmerica,
  faFolderOpen,
  faCodeBranch,
  faNetworkWired,
  faPlay,
  faStopwatch,
  faTerminal,
  faUsers,
} from '@fortawesome/free-solid-svg-icons';
import { createElement, lazy } from 'react';
import { Navigate, useLocation } from 'react-router';
import ServerActivity from '@/pages/server/activity/ServerActivity.tsx';
import ServerBackups from '@/pages/server/backups/ServerBackups.tsx';
import ServerSystemBackups from '@/pages/server/backups/system/ServerSystemBackups.tsx';
import DatabaseExplorerView from '@/pages/server/databases/explorer/DatabaseExplorerView.tsx';
import DatabaseInstanceExplorerView from '@/pages/server/databases/instances/DatabaseInstanceExplorerView.tsx';
import ServerDatabaseInstances from '@/pages/server/databases/instances/ServerDatabaseInstances.tsx';
import ServerDatabases from '@/pages/server/databases/ServerDatabases.tsx';
import FileSqliteQuery from '@/pages/server/files/editor/FileSqliteQuery.tsx';
import ServerFiles from '@/pages/server/files/ServerFiles.tsx';
import ServerFilesTrash from '@/pages/server/files/trash/ServerFilesTrash.tsx';
import ServerFirewall from '@/pages/server/network/firewall/ServerFirewall.tsx';
import ServerNetwork from '@/pages/server/network/ServerNetwork.tsx';
import ServerTunnel from '@/pages/server/network/tunnel/ServerTunnel.tsx';
import ScheduleView from '@/pages/server/schedules/ScheduleView.tsx';
import ServerSchedules from '@/pages/server/schedules/ServerSchedules.tsx';
import ServerSettings from '@/pages/server/settings/ServerSettings.tsx';
import ServerSplit from '@/pages/server/split/ServerSplit.tsx';
import ServerStartup from '@/pages/server/startup/ServerStartup.tsx';
import ServerSubdomains from '@/pages/server/subdomains/ServerSubdomains.tsx';
import ServerSubusers from '@/pages/server/subusers/ServerSubusers.tsx';
import { getTranslations } from '@/providers/TranslationProvider.tsx';

const ServerConsole = lazy(() => import('@/pages/server/console/ServerConsole.tsx'));
const PopoutConsole = lazy(() => import('@/pages/server/console/PopoutConsole.tsx'));
const ServerResourceHistory = lazy(() => import('@/pages/server/console/history/ServerResourceHistory.tsx'));
const ServerCrashes = lazy(() => import('@/pages/server/console/crashes/ServerCrashes.tsx'));
const ServerFilesEditor = lazy(() => import('@/pages/server/files/editor/FileEditor.tsx'));
const FileRevisionDiff = lazy(() => import('@/pages/server/files/editor/FileRevisionDiff.tsx'));
const DatabaseInstanceView = lazy(() => import('@/pages/server/databases/instances/DatabaseInstanceView.tsx'));

function LegacySnapshotsRedirect() {
  const location = useLocation();
  const pathname = location.pathname.replace(/^(\/server\/[^/]+)\/backups/, '$1/snapshots');
  return createElement(Navigate, { replace: true, to: { pathname, search: location.search, hash: location.hash } });
}

const routes: ServerRouteDefinition[] = [
  {
    name: () => getTranslations().t('pages.server.console.title', {}),
    icon: faTerminal,
    path: '/',
    element: ServerConsole,
    exact: true,
    activeMatches: ['/server/:id/console/history', '/server/:id/console/crashes'],
    permission: null,
  },
  {
    name: undefined,
    path: '/console/popout',
    element: PopoutConsole,
    permission: null,
  },
  {
    name: undefined,
    path: '/console/history',
    element: ServerResourceHistory,
    permission: null,
  },
  {
    name: undefined,
    path: '/console/crashes',
    element: ServerCrashes,
    permission: 'control.read-console',
  },
  {
    name: () => getTranslations().t('pages.server.files.title', {}),
    icon: faFolderOpen,
    path: '/files',
    element: ServerFiles,
    permission: 'files.read',
  },
  {
    name: undefined,
    path: '/files/trash',
    element: ServerFilesTrash,
    permission: 'files.read',
  },
  {
    name: undefined,
    path: '/files/diff',
    element: FileRevisionDiff,
    permission: 'files.read-content',
  },
  {
    name: undefined,
    path: '/files/sqlite',
    element: FileSqliteQuery,
    permission: 'files.query-raw',
  },
  {
    name: undefined,
    path: '/files/:action',
    element: ServerFilesEditor,
    permission: ['files.read-content', 'files.create'],
  },
  {
    name: () => getTranslations().t('pages.server.databases.title', {}),
    icon: faDatabase,
    path: '/databases',
    element: ServerDatabases,
    permission: ['databases.read', 'database-instances.read'],
  },
  {
    name: undefined,
    path: '/databases/instances',
    element: ServerDatabaseInstances,
    permission: 'database-instances.read',
  },
  {
    name: undefined,
    path: '/databases/instances/:id',
    element: DatabaseInstanceView,
    permission: 'database-instances.read',
  },
  {
    name: undefined,
    path: '/databases/instances/:id/databases/:databaseId/explore',
    element: DatabaseInstanceExplorerView,
    permission: 'database-instances.query',
  },
  {
    name: undefined,
    path: '/databases/:id/explore',
    element: DatabaseExplorerView,
    permission: 'databases.query',
  },
  {
    name: () => getTranslations().t('pages.server.schedules.title', {}),
    icon: faStopwatch,
    path: '/schedules',
    element: ServerSchedules,
    permission: 'schedules.read',
  },
  {
    name: undefined,
    path: '/schedules/:id',
    element: ScheduleView,
    permission: 'schedules.read',
  },
  {
    name: () => getTranslations().t('pages.server.subusers.title', {}),
    icon: faUsers,
    path: '/subusers',
    element: ServerSubusers,
    permission: 'subusers.read',
  },
  {
    name: 'Server Split',
    icon: faCodeBranch,
    path: '/split',
    element: ServerSplit,
    permission: null,
  },
  {
    name: 'Subdomains',
    icon: faEarthAmerica,
    path: '/subdomains',
    element: ServerSubdomains,
    permission: null,
  },
  {
    name: () => getTranslations().t('pages.server.backups.title', {}),
    icon: faBoxArchive,
    path: '/snapshots',
    element: ServerBackups,
    permission: 'backups.read',
  },
  {
    name: undefined,
    path: '/snapshots/system',
    element: ServerSystemBackups,
    permission: 'backups.read',
  },
  { name: undefined, path: '/backups', element: LegacySnapshotsRedirect, permission: 'backups.read' },
  { name: undefined, path: '/backups/system', element: LegacySnapshotsRedirect, permission: 'backups.read' },
  {
    name: () => getTranslations().t('pages.server.network.title', {}),
    icon: faNetworkWired,
    path: '/network',
    element: ServerNetwork,
    permission: ['allocations.read', 'firewall.read', 'connections.read'],
  },
  {
    name: undefined,
    path: '/network/firewall',
    element: ServerFirewall,
    permission: 'firewall.read',
  },
  {
    name: undefined,
    path: '/network/connections',
    element: ServerTunnel,
    permission: 'connections.read',
  },
  {
    name: () => getTranslations().t('pages.server.startup.title', {}),
    icon: faPlay,
    path: '/startup',
    element: ServerStartup,
    permission: 'startup.read',
  },
  {
    name: () => getTranslations().t('pages.server.settings.title', {}),
    icon: faCog,
    path: '/settings',
    element: ServerSettings,
    permission: ['settings.*'],
  },
  {
    name: () => getTranslations().t('pages.server.activity.title', {}),
    icon: faBriefcase,
    path: '/activity',
    element: ServerActivity,
    permission: 'activity.read',
  },
];

export default routes;

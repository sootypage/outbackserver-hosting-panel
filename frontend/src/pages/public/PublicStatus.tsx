import { Badge, Loader, Tooltip } from '@mantine/core';
import { IconActivity, IconMapPin } from '@tabler/icons-react';
import { useQuery } from '@tanstack/react-query';
import { useEffect } from 'react';
import { axiosInstance } from '@/api/axios.ts';
import { useGlobalStore } from '@/stores/global.ts';
import { useRelativePageStore } from '@/stores/relativePage.ts';

type Status = 'online' | 'offline' | 'maintenance' | 'checking';
type Day = { day: string; online: number; offline: number; maintenance: number };
type NodeStatus = {
  uuid: string;
  name: string;
  region: string;
  status: Status;
  checked_at: string | null;
  history: Day[];
};
const states: Record<Status, { label: string; color: string }> = {
  online: { label: 'Operational', color: 'teal' },
  offline: { label: 'Offline', color: 'red' },
  maintenance: { label: 'Maintenance', color: 'yellow' },
  checking: { label: 'Awaiting check', color: 'gray' },
};
const dayFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeZone: 'UTC' });
function utcDate(date: string) {
  return new Date(date + 'T00:00:00Z');
}
function formatUptime(online: number, total: number) {
  return total ? (online / total).toLocaleString(undefined, { style: 'percent', maximumFractionDigits: 2 }) : null;
}

function History({ node, dates }: { node: NodeStatus; dates: string[] }) {
  const days = new Map(node.history.map((day) => [day.day, day]));
  const online = node.history.reduce((count, day) => count + day.online, 0);
  const offline = node.history.reduce((count, day) => count + day.offline, 0);
  const uptime = formatUptime(online, online + offline);
  return (
    <article className='public-card status-node'>
      <div className='status-node-heading'>
        <div>
          <h2>{node.name}</h2>
          <p>
            <IconMapPin size={15} />
            {node.region}
          </p>
        </div>
        <Badge size='lg' color={states[node.status].color} variant='light'>
          {states[node.status].label}
        </Badge>
      </div>
      <div className='status-history-header'>
        <span>Last 30 days</span>
        <strong>{uptime ? `${uptime} measured uptime` : 'No uptime measurements'}</strong>
      </div>
      <div className='status-bars' aria-label={`30-day uptime for ${node.name}`}>
        {dates.map((key) => {
          const day = days.get(key);
          const measured = day ? day.online + day.offline : 0;
          const state = !day
            ? 'checking'
            : day.offline
              ? day.online
                ? 'partial'
                : 'offline'
              : day.maintenance
                ? 'maintenance'
                : day.online
                  ? 'online'
                  : 'checking';
          const formatted = dayFormat.format(utcDate(key));
          const label = day
            ? `${formatted}. ${measured ? formatUptime(day.online, measured) + ' uptime.' : 'No uptime measurements.'}${day.maintenance ? ' Maintenance recorded.' : ''}`
            : `${formatted}. No recorded checks.`;
          return (
            <Tooltip key={key} label={label} events={{ hover: true, focus: true, touch: true }} multiline maw={220}>
              <span className={`status-bar status-bar-${state}`} tabIndex={0} aria-label={label} />
            </Tooltip>
          );
        })}
      </div>
      <div className='status-history-footer'>
        <span>{dayFormat.format(utcDate(dates[0]))}</span>
        <span>Today (UTC)</span>
      </div>
    </article>
  );
}

export default function PublicStatus() {
  const name = useGlobalStore((state) => state.settings.app.name);
  const setTitle = useRelativePageStore((state) => state.setTitle);
  useEffect(() => {
    setTitle('Service status | ' + name);
  }, [setTitle, name]);
  const query = useQuery({
    queryKey: ['public-status'],
    queryFn: async () => (await axiosInstance.get<{ nodes: NodeStatus[]; today: string }>('/api/public/status')).data,
    refetchInterval: 30000,
    refetchIntervalInBackground: true,
  });
  const nodes = query.data?.nodes ?? [];
  const issues = nodes.filter((node) => node.status === 'offline').length;
  const maintenance = nodes.filter((node) => node.status === 'maintenance').length;
  const waiting = nodes.filter((node) => node.status === 'checking').length;
  const summary = issues
    ? `${issues} ${issues === 1 ? 'node is' : 'nodes are'} offline`
    : maintenance
      ? `${maintenance} ${maintenance === 1 ? 'node is' : 'nodes are'} under maintenance`
      : waiting
        ? 'Awaiting node checks'
        : nodes.length
          ? 'All nodes operational'
          : 'No nodes are published yet';
  const today = query.data?.today;
  const dates = today
    ? Array.from({ length: 30 }, (_, index) => {
        const date = utcDate(today);
        date.setUTCDate(date.getUTCDate() - (29 - index));
        return date.toISOString().slice(0, 10);
      })
    : [];
  return (
    <section className='public-shell public-section status-page'>
      <header>
        <h1>Service status</h1>
        <p>Live node health and uptime over the last 30 days.</p>
      </header>
      {query.isPending && <Loader aria-label='Loading service status' color='orange' />}
      {query.error && (
        <p role='alert' className='status-error'>
          Could not refresh status. The page will try again in 30 seconds.
        </p>
      )}
      {query.data && (
        <>
          <div className={`public-card status-summary ${issues ? 'status-summary-issue' : ''}`}>
            <IconActivity size={25} aria-hidden='true' />
            <div>
              <strong aria-live='polite'>{summary}</strong>
              <p>Nodes are checked and this page refreshes every 30 seconds.</p>
            </div>
          </div>
          {nodes.length > 0 && (
            <div className='status-legend'>
              {[
                ['online', 'Operational'],
                ['partial', 'Partial outage'],
                ['offline', 'Offline'],
                ['maintenance', 'Maintenance'],
                ['checking', 'No data'],
              ].map(([state, label]) => (
                <span key={state}>
                  <i className={`status-bar-${state}`} />
                  {label}
                </span>
              ))}
            </div>
          )}
          <div className='status-list'>
            {nodes.map((node) => (
              <History node={node} dates={dates} key={node.uuid} />
            ))}
          </div>
          {nodes.length > 0 && (
            <p className='status-footnote'>
              Uptime uses recorded checks. Maintenance and periods without checks are excluded from the uptime
              percentage.
            </p>
          )}
        </>
      )}
    </section>
  );
}

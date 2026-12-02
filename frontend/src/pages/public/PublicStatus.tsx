import { Alert, Badge, Card, Group, Loader, Stack, Text, Title, Tooltip } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { axiosInstance } from '@/api/axios.ts';
import AccountContentContainer from '@/elements/containers/AccountContentContainer.tsx';
import './public.css';

type Status = 'online' | 'offline' | 'maintenance' | 'checking' | 'unconfigured';
type Day = { day: string; online: number; offline: number; maintenance: number };
type Service = {
  uuid: string;
  name: string;
  region?: string;
  status: Status;
  checked_at: string | null;
  history: Day[];
};

const states: Record<Status, { label: string; color: string }> = {
  online: { label: 'Operational', color: 'teal' },
  offline: { label: 'Offline', color: 'red' },
  maintenance: { label: 'Maintenance', color: 'yellow' },
  checking: { label: 'Awaiting check', color: 'gray' },
  unconfigured: { label: 'Not configured', color: 'gray' },
};
const dayFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeZone: 'UTC' });
const utcDate = (date: string) => new Date(date + 'T00:00:00Z');
const formatUptime = (online: number, total: number) =>
  total ? (online / total).toLocaleString(undefined, { style: 'percent', maximumFractionDigits: 2 }) : null;

function History({ service, dates }: { service: Service; dates: string[] }) {
  const days = new Map(service.history.map((day) => [day.day, day]));
  const online = service.history.reduce((count, day) => count + day.online, 0);
  const offline = service.history.reduce((count, day) => count + day.offline, 0);
  const uptime = formatUptime(online, online + offline);
  return (
    <Card withBorder component='article'>
      <Stack>
        <Group justify='space-between'>
          <div>
            <Title order={3}>{service.name}</Title>
            {service.region && (
              <Text c='dimmed' size='sm'>
                {service.region}
              </Text>
            )}
          </div>
          <Badge color={states[service.status].color} variant='light'>
            {states[service.status].label}
          </Badge>
        </Group>
        <Group justify='space-between' c='dimmed'>
          <Text size='sm'>Last 30 days</Text>
          <Text size='sm'>{uptime ? `${uptime} measured uptime` : 'No uptime measurements'}</Text>
        </Group>
        <div className='status-bars' aria-label={`30-day uptime for ${service.name}`}>
          {dates.map((key) => {
            const day = days.get(key);
            const state = day?.offline
              ? day.online
                ? 'partial'
                : 'offline'
              : day?.maintenance
                ? 'maintenance'
                : day?.online
                  ? 'online'
                  : 'checking';
            const measured = day ? formatUptime(day.online, day.online + day.offline) : null;
            const formatted = dayFormat.format(utcDate(key));
            const label = `${formatted}. ${measured ? measured + ' uptime.' : day?.maintenance ? 'Maintenance recorded.' : 'No recorded checks.'}`;
            return (
              <Tooltip key={key} label={label} events={{ hover: true, focus: true, touch: true }} multiline maw={220}>
                <span className={`status-bar status-bar-${state}`} tabIndex={0} aria-label={label} />
              </Tooltip>
            );
          })}
        </div>
        <Group justify='space-between'>
          <Text c='dimmed' size='xs'>
            {dates[0] && dayFormat.format(utcDate(dates[0]))}
          </Text>
          <Text c='dimmed' size='xs'>
            Today (UTC)
          </Text>
        </Group>
      </Stack>
    </Card>
  );
}

export default function PublicStatus() {
  const query = useQuery({
    queryKey: ['public-status'],
    queryFn: async () =>
      (await axiosInstance.get<{ nodes: Service[]; services: Service[]; today: string }>('/api/public/status')).data,
    refetchInterval: 30_000,
    refetchIntervalInBackground: true,
    retry: false,
  });
  const today = query.data?.today;
  const dates = today
    ? Array.from({ length: 30 }, (_, index) => {
        const date = utcDate(today);
        date.setUTCDate(date.getUTCDate() - (29 - index));
        return date.toISOString().slice(0, 10);
      })
    : [];
  return (
    <AccountContentContainer title='Service status' subtitle='Refreshes every 30 seconds'>
      <Stack gap='lg'>
        {query.isPending && <Loader aria-label='Loading service status' />}
        {query.error && <Alert color='orange'>Could not refresh status. The page will try again in 30 seconds.</Alert>}
        {query.data && (
          <>
            <Title order={2}>Services</Title>
            {(query.data.services ?? []).map((service) => (
              <History service={service} dates={dates} key={service.uuid} />
            ))}
            <Title order={2}>Hosting nodes</Title>
            {query.data.nodes.length ? (
              query.data.nodes.map((node) => <History service={node} dates={dates} key={node.uuid} />)
            ) : (
              <Text c='dimmed'>No nodes are published yet.</Text>
            )}
            <Text c='dimmed' size='sm'>
              Uptime uses recorded checks. The panel’s own history measures internal health while its monitor is
              running.
            </Text>
          </>
        )}
      </Stack>
    </AccountContentContainer>
  );
}

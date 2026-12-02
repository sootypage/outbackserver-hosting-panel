import { Alert, Anchor, Badge, Button, Card, Code, Group, Loader, Modal, Stack, Text, Title } from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import { checkReleases, getReleases, installRelease, releasesKey, type ReleaseTarget } from '@/api/releases.ts';
import { useAdminCan } from '@/plugins/usePermissions.ts';

const labels = { panel: 'Panel', wings: 'Wings node', 'db-agent': 'Database agent' };
export default function HostingUpdates() {
  const canManage = useAdminCan('settings.update');
  const canUpgradeNodes = useAdminCan('nodes.upgrade');
  const canUpgradeAgents = useAdminCan('database-agent-hosts.upgrade');
  const qc = useQueryClient();
  const query = useQuery({ queryKey: releasesKey, queryFn: getReleases, refetchInterval: 15000 });
  const [target, setTarget] = useState<ReleaseTarget | null>(null);
  const check = useMutation({ mutationFn: checkReleases, onSuccess: (data) => qc.setQueryData(releasesKey, data) });
  const install = useMutation({
    mutationFn: (target: ReleaseTarget) => installRelease(target.target, target.release?.tag ?? ''),
    onSuccess: async () => {
      setTarget(null);
      await qc.invalidateQueries({ queryKey: releasesKey });
    },
  });
  return (
    <Stack>
      <Group justify='space-between'>
        <Title order={2}>GitHub releases</Title>
        {canManage && (
          <Button variant='light' loading={check.isPending} onClick={() => check.mutate()}>
            Check for updates
          </Button>
        )}
      </Group>
      {query.isPending && <Loader />}
      {(query.error || check.error) && <Alert color='red'>{httpErrorToHuman(check.error ?? query.error)}</Alert>}
      {query.data && !query.data.repository && (
        <Alert title='Connect your GitHub repository'>
          Set <Code>OUTBACK_RELEASE_REPOSITORY</Code> to your repository’s owner/name in the panel deployment, then
          restart it. Published releases appear here for the panel, Discord worker, Wings nodes and database agents.
        </Alert>
      )}
      {query.data?.repository && (
        <>
          <Text c='dimmed'>
            Release source{' '}
            <Anchor href={`https://github.com/${query.data.repository}/releases`} target='_blank' rel='noreferrer'>
              {query.data.repository}
            </Anchor>
          </Text>
          {query.data.targets.map((item) => {
            const busy = item.job?.status === 'queued' || item.job?.status === 'running';
            const canInstall =
              canManage &&
              (item.component === 'panel' || (item.component === 'wings' ? canUpgradeNodes : canUpgradeAgents));
            return (
              <Card key={item.target} withBorder>
                <Stack>
                  <Group justify='space-between'>
                    <div>
                      <Title order={3}>{item.name}</Title>
                      <Text c='dimmed' size='sm'>
                        {item.target === 'discord' ? 'Discord worker' : labels[item.component]} ·{' '}
                        {item.current ?? 'Installed version not reported'}
                      </Text>
                    </div>
                    <Badge color={busy ? 'blue' : item.release ? 'orange' : 'teal'}>
                      {item.job?.status === 'queued'
                        ? 'Queued'
                        : busy
                          ? 'Updating'
                          : item.release
                            ? 'Update available'
                            : 'No newer release'}
                    </Badge>
                  </Group>
                  {item.job && (
                    <Text size='sm'>
                      Last deployment · {item.job.tag} · {item.job.status}
                    </Text>
                  )}
                  {item.release && (
                    <Group>
                      <Anchor href={item.release.url} target='_blank' rel='noreferrer'>
                        {item.release.tag} release notes
                      </Anchor>
                      {canInstall && (
                        <Button
                          size='compact-sm'
                          disabled={busy || !item.runner_configured}
                          onClick={() => {
                            install.reset();
                            setTarget(item);
                          }}
                        >
                          Install update
                        </Button>
                      )}
                    </Group>
                  )}
                  {canInstall && item.release && !item.runner_configured && (
                    <Text size='sm' c='dimmed'>
                      Enable one-click updates using installer option 7 on the host for <Code>{item.target}</Code>.
                    </Text>
                  )}
                </Stack>
              </Card>
            );
          })}
        </>
      )}
      <Modal opened={!!target} title={`Update ${target?.name ?? ''}`} onClose={() => setTarget(null)}>
        <Stack>
          <Text>The update deploys {target?.release?.tag}. This service can restart during installation.</Text>
          {install.error && <Alert color='red'>{httpErrorToHuman(install.error)}</Alert>}
          <Button
            loading={install.isPending}
            onClick={() => {
              if (target) install.mutate(target);
            }}
          >
            Install update
          </Button>
        </Stack>
      </Modal>
    </Stack>
  );
}

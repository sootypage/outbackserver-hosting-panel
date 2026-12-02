import {
  Alert,
  Anchor,
  Badge,
  Button,
  Card,
  Code,
  Group,
  Loader,
  Modal,
  Progress,
  Stack,
  Text,
  Title,
} from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import { checkReleases, getReleases, installRelease, releasesKey, type ReleaseTarget } from '@/api/releases.ts';
import { useAdminCan } from '@/plugins/usePermissions.ts';

const labels = { panel: 'Panel', wings: 'Wings node', 'db-agent': 'Database agent' };

const deploymentStages = {
  queued: { label: 'Waiting for the host updater', step: 1, estimate: [30, 270] },
  downloading: { label: 'Downloading the Docker image', step: 2, estimate: [20, 240] },
  restarting: { label: 'Restarting the service with the new image', step: 3, estimate: [10, 105] },
  checking: { label: 'Checking that the service is ready', step: 4, estimate: [5, 60] },
  rolling_back: { label: 'Restoring the previous image', step: null, estimate: [10, 120] },
  running: { label: 'Installing the update', step: null, estimate: [30, 270] },
};

type Deployment = NonNullable<ReleaseTarget['job']>;

function isBusy(job: ReleaseTarget['job']) {
  return job?.status === 'queued' || job?.status === 'running';
}

function elapsedSince(now: number, timestamp?: string) {
  const start = timestamp ? Date.parse(timestamp) : NaN;
  return Number.isFinite(start) ? Math.max(0, Math.floor((now - start) / 1000)) : undefined;
}

function duration(seconds: number) {
  const minutes = Math.floor(seconds / 60);
  return minutes ? `${minutes}m ${seconds % 60}s` : `${seconds}s`;
}

function DeploymentProgress({ job }: { job: Deployment }) {
  const busy = isBusy(job);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!busy) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [busy]);

  const elapsed = elapsedSince(busy || !job.updated ? now : Date.parse(job.updated), job.created);
  const timing = elapsed === undefined || !Number.isFinite(elapsed) ? '' : duration(elapsed);

  if (job.status === 'applied') {
    return (
      <Alert color='green'>
        Update {job.tag} installed successfully{timing && ` in ${timing}`}.
      </Alert>
    );
  }
  if (job.status === 'failed') {
    return (
      <Alert color='red'>
        Update {job.tag} failed{timing && ` after ${timing}`}.{' '}
        {job.phase === 'downloading'
          ? 'The image could not be downloaded.'
          : 'Check the host updater logs for details.'}
      </Alert>
    );
  }

  const stage = deploymentStages[job.status === 'queued' ? 'queued' : (job.phase ?? 'running')];
  const stageElapsed = elapsedSince(now, job.updated);
  const firstTime = Math.max(0, stage.estimate[0] - (stageElapsed ?? 0));
  const lastTime = Math.max(0, stage.estimate[1] - (stageElapsed ?? 0));
  const estimate =
    stageElapsed === undefined || lastTime === 0
      ? 'Waiting for the host to report progress.'
      : `Estimated time remaining ${firstTime > 0 ? `${duration(Math.ceil(firstTime / 10) * 10)}–` : 'up to '}${duration(Math.ceil(lastTime / 10) * 10)}`;

  return (
    <Stack gap='xs'>
      <Group justify='space-between'>
        <Text size='sm' fw={600}>
          {stage.label}
        </Text>
        {stage.step && (
          <Text size='sm' c='dimmed'>
            Step {stage.step} of 4
          </Text>
        )}
      </Group>
      {stage.step && (
        <Progress value={(stage.step - 0.5) * 25} animated aria-label={`Update stage ${stage.step} of 4`} />
      )}
      <Text size='sm' c='dimmed'>
        {job.tag}
        {timing && ` · ${timing} elapsed`} · {estimate}
      </Text>
    </Stack>
  );
}

export default function HostingUpdates() {
  const canManage = useAdminCan('settings.update');
  const canUpgradeNodes = useAdminCan('nodes.upgrade');
  const canUpgradeAgents = useAdminCan('database-agent-hosts.upgrade');
  const qc = useQueryClient();
  const query = useQuery({
    queryKey: releasesKey,
    queryFn: getReleases,
    retry: false,
    refetchInterval: (current) => (current.state.data?.targets.some((item) => isBusy(item.job)) ? 2000 : 15000),
    refetchIntervalInBackground: true,
  });
  const [target, setTarget] = useState<ReleaseTarget | null>(null);
  const panelJob = query.data?.targets.find((item) => item.target === 'panel')?.job;
  const panelBusy = !!panelJob && isBusy(panelJob);
  const activePanelUpdate = useRef<string | null>(null);
  useEffect(() => {
    if (panelBusy && panelJob) activePanelUpdate.current = panelJob.uuid;
    if (panelJob?.status === 'applied' && activePanelUpdate.current === panelJob.uuid) {
      const reload = window.setTimeout(() => {
        activePanelUpdate.current = null;
        window.location.reload();
      }, 1500);
      return () => window.clearTimeout(reload);
    }
  }, [panelBusy, panelJob]);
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
      {query.error && panelBusy && (
        <Alert color='blue'>
          Reconnecting to the panel. Update progress will resume when the panel is back online.
        </Alert>
      )}
      {(check.error || (query.error && !panelBusy)) && (
        <Alert color='red'>{httpErrorToHuman(check.error ?? query.error)}</Alert>
      )}
      {query.data?.release_error && <Alert color='yellow'>{query.data.release_error}</Alert>}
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
            const busy = isBusy(item.job);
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
                    <Badge color={busy ? 'blue' : item.release || query.data?.release_error ? 'orange' : 'teal'}>
                      {item.job?.status === 'queued'
                        ? 'Queued'
                        : busy
                          ? 'Updating'
                          : item.release
                            ? 'Update available'
                            : query.data?.release_error
                              ? 'Release check unavailable'
                              : 'No newer release'}
                    </Badge>
                  </Group>
                  {item.job && <DeploymentProgress key={item.job.uuid} job={item.job} />}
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
          <Text>The update installs {target?.release?.tag} and restarts the service automatically.</Text>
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

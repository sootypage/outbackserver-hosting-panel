import {
  Alert,
  Anchor,
  Button,
  Card,
  Group,
  Loader,
  NumberInput,
  PasswordInput,
  Select,
  SimpleGrid,
  Stack,
  Switch,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import { getAdminDns, publishNodeDns, saveDns, type DnsSettings } from '@/api/dns.ts';
import AdminContentContainer from '@/elements/containers/AdminContentContainer.tsx';

const queryKey = ['admin', 'dns'];

function ConnectionForm({ config, onSaved }: { config: DnsSettings | null; onSaved?: () => void }) {
  const [zoneId, setZoneId] = useState(config?.zone_id ?? '');
  const [suffix, setSuffix] = useState(config?.suffix ?? '');
  const [token, setToken] = useState('');
  const [price, setPrice] = useState(config?.price ?? 0);
  const [enabled, setEnabled] = useState(config?.enabled ?? true);
  const queryClient = useQueryClient();
  const save = useMutation({
    mutationFn: () => saveDns({ zone_id: zoneId.trim(), suffix: suffix.trim(), token, price, enabled }),
    onSuccess: async () => {
      setToken('');
      await queryClient.invalidateQueries({ queryKey });
      onSaved?.();
    },
  });

  return (
    <Card withBorder>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save.mutate();
        }}
      >
        <Stack>
          <Title order={3}>{config?.zone_name ?? 'Connect a Cloudflare domain'}</Title>
          <Text>
            Use a token with <b>Zone → Zone → Read</b> and <b>Zone → DNS → Edit</b> for this domain. Copy the zone ID
            from Cloudflare’s domain overview.
          </Text>
          <Anchor
            href='https://developers.cloudflare.com/fundamentals/api/get-started/create-token/'
            target='_blank'
            rel='noreferrer'
          >
            Cloudflare API token guide
          </Anchor>
          {config && <Alert color='green'>Connected to {config.zone_name}</Alert>}
          <SimpleGrid cols={{ base: 1, sm: 2 }}>
            <TextInput
              label='Cloudflare zone ID'
              required
              readOnly={!!config}
              maxLength={32}
              value={zoneId}
              onChange={(event) => setZoneId(event.currentTarget.value)}
            />
            <PasswordInput
              label='API token'
              required={!config}
              value={token}
              description={config ? 'Leave blank to keep the saved token.' : 'The token is stored encrypted.'}
              onChange={(event) => setToken(event.currentTarget.value)}
            />
            <TextInput
              label='Customer subdomain suffix'
              required
              placeholder='play.example.com'
              description='Customers can choose a name like survival.play.example.com.'
              value={suffix}
              onChange={(event) => setSuffix(event.currentTarget.value)}
            />
            <NumberInput
              label='One-time price (AUD cents)'
              description='Set to 0 for free requests.'
              min={0}
              max={9999999}
              allowDecimal={false}
              value={price}
              onChange={(value) => setPrice(Number(value))}
            />
          </SimpleGrid>
          <Switch
            label='Accept new subdomain requests and purchases'
            checked={enabled}
            onChange={(event) => setEnabled(event.currentTarget.checked)}
          />
          {save.error && <Alert color='red'>{httpErrorToHuman(save.error)}</Alert>}
          {save.isSuccess && <Alert color='green'>DNS settings saved.</Alert>}
          <Group>
            <Button type='submit' loading={save.isPending}>
              {config ? 'Save settings' : 'Connect Cloudflare'}
            </Button>
          </Group>
        </Stack>
      </form>
    </Card>
  );
}

function PublishNodeForm({ nodes }: { nodes: [string, string, string][] }) {
  const [id, setId] = useState<string | null>(null);
  const [ip, setIp] = useState('');
  const publish = useMutation({ mutationFn: (node: string) => publishNodeDns(node, ip.trim()) });
  return (
    <Card withBorder>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (id) publish.mutate(id);
        }}
      >
        <Stack>
          <Title order={3}>Publish a node address</Title>
          <Text>
            Set the node’s public hostname in its settings first. Enter the node’s public IP here to create or update
            its DNS-only A or AAAA record. You can publish IPv4 and IPv6 separately.
          </Text>
          <SimpleGrid cols={{ base: 1, sm: 2 }}>
            <Select
              label='Node'
              placeholder='Choose a node with a public hostname'
              required
              searchable
              value={id}
              onChange={setId}
              data={nodes.map(([id, name, hostname]) => ({ value: id, label: `${name} · ${hostname}` }))}
            />
            <TextInput
              label='Public IP address'
              placeholder='203.0.113.10'
              required
              value={ip}
              onChange={(event) => setIp(event.currentTarget.value)}
            />
          </SimpleGrid>
          {publish.error && <Alert color='red'>{httpErrorToHuman(publish.error)}</Alert>}
          {publish.data && (
            <Alert color='green'>
              Published {publish.data.type} {publish.data.name} → {publish.data.target}
            </Alert>
          )}
          <Group>
            <Button type='submit' loading={publish.isPending} disabled={!id}>
              Publish DNS record
            </Button>
          </Group>
        </Stack>
      </form>
    </Card>
  );
}

export default function AdminDns() {
  const query = useQuery({ queryKey, queryFn: getAdminDns });
  const [adding, setAdding] = useState(false);
  const configurations = query.data?.configurations ?? (query.data?.configuration ? [query.data.configuration] : []);
  return (
    <AdminContentContainer title='DNS'>
      <Stack>
        {query.isPending && <Loader />}
        {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
        {query.data && (
          <>
            <Group justify='space-between'>
              <Title order={2}>Cloudflare domains</Title>
              {!!configurations.length && (
                <Button onClick={() => setAdding((value) => !value)} variant='light'>
                  {adding ? 'Cancel' : 'Add domain'}
                </Button>
              )}
            </Group>
            {(adding || !configurations.length) && <ConnectionForm config={null} onSaved={() => setAdding(false)} />}
            {configurations.map((config) => (
              <ConnectionForm key={config.zone_id} config={config} />
            ))}
            <Card withBorder>
              <Stack>
                <Title order={3}>Self-hosted DNS</Title>
                <Text>Configure the panel’s DNS API URL, bearer token and hosted domains in its environment.</Text>
                {query.data.custom_suffixes?.length ? (
                  <Text>Configured domains {query.data.custom_suffixes.join(', ')}</Text>
                ) : (
                  <Text c='dimmed'>No self-hosted domains are configured.</Text>
                )}
              </Stack>
            </Card>
            {(!!configurations.length || !!query.data.custom_suffixes?.length) && (
              <PublishNodeForm nodes={query.data.nodes} />
            )}
          </>
        )}
      </Stack>
    </AdminContentContainer>
  );
}

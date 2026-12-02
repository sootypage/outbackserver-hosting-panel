import {
  Alert,
  Badge,
  Button,
  Card,
  Code,
  CopyButton,
  Group,
  Loader,
  Select,
  SimpleGrid,
  Stack,
  Table,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import { addDomain, getDomains, removeDomain, verifyDomain, type Domain } from '@/api/dns.ts';
import { money } from '@/api/shop.ts';
import ServerContentContainer from '@/elements/containers/ServerContentContainer.tsx';
import { useServerStore } from '@/stores/server.ts';

function RecordValue({ value }: { value: string }) {
  return (
    <Group gap='xs' wrap='wrap'>
      <Code style={{ whiteSpace: 'normal', overflowWrap: 'anywhere' }}>{value}</Code>
      <CopyButton value={value}>
        {({ copied, copy }) => (
          <Button size='compact-xs' variant='subtle' onClick={copy}>
            {copied ? 'Copied' : 'Copy'}
          </Button>
        )}
      </CopyButton>
    </Group>
  );
}

function RecordInstructions({ domain, target }: { domain: Domain; target: string }) {
  return (
    <Stack gap='sm'>
      <Text size='sm'>
        Add these records at the DNS provider for your domain. Some providers append your zone automatically in the Name
        field. Set the address record to DNS only if your provider offers a proxy.
      </Text>
      <Table.ScrollContainer minWidth={450}>
        <Table>
          <Table.Thead>
            <Table.Tr>
              <Table.Th>Type</Table.Th>
              <Table.Th>Name</Table.Th>
              <Table.Th>Target or value</Table.Th>
            </Table.Tr>
          </Table.Thead>
          <Table.Tbody>
            <Table.Tr>
              <Table.Td>CNAME</Table.Td>
              <Table.Td>
                <RecordValue value={domain.name} />
              </Table.Td>
              <Table.Td>
                <RecordValue value={target} />
              </Table.Td>
            </Table.Tr>
            <Table.Tr>
              <Table.Td>TXT</Table.Td>
              <Table.Td>
                <RecordValue value={`_calagopus.${domain.name}`} />
              </Table.Td>
              <Table.Td>
                <RecordValue value={`calagopus=${domain.uuid}`} />
              </Table.Td>
            </Table.Tr>
          </Table.Tbody>
        </Table>
      </Table.ScrollContainer>
      <Text size='sm' c='dimmed'>
        For a root domain such as example.com, use your provider’s ALIAS or flattened CNAME if supported. Otherwise add
        A or AAAA records matching the node’s public addresses, or use a subdomain such as play.example.com. After
        saving, allow time for DNS to update and select Verify DNS.
      </Text>
    </Stack>
  );
}

export default function ServerSubdomains() {
  const server = useServerStore((state) => state.server);
  const queryClient = useQueryClient();
  const queryKey = ['server', server.uuid, 'subdomains'];
  const [label, setLabel] = useState('');
  const [suffix, setSuffix] = useState<string | null>(null);
  const [custom, setCustom] = useState('');
  const [removing, setRemoving] = useState<string | null>(null);
  const query = useQuery({
    queryKey,
    queryFn: () => getDomains(server.uuid),
    refetchInterval: (query) =>
      query.state.data?.domains.some(
        (domain) => domain.kind === 'managed' && ['pending', 'deleting'].includes(domain.status),
      )
        ? 5000
        : false,
  });
  const data = query.data;
  const offers = data?.offers ?? (data?.offer ? [data.offer] : []);
  const offer = offers.find((item) => item.suffix === suffix) ?? offers[0];
  const refresh = async () => {
    await Promise.all([
      queryClient.invalidateQueries({ queryKey }),
      queryClient.invalidateQueries({ queryKey: ['shop'] }),
    ]);
  };
  const mutation = useMutation({
    mutationFn: (action: { type: 'managed' | 'custom' } | { type: 'verify' | 'remove'; id: string }) => {
      switch (action.type) {
        case 'managed':
          return addDomain(server.uuid, {
            kind: 'managed',
            label,
            suffix: offer?.suffix,
            expected_price: offer?.price ?? 0,
          });
        case 'custom':
          return addDomain(server.uuid, { kind: 'custom', name: custom });
        case 'verify':
          return verifyDomain(server.uuid, action.id);
        case 'remove':
          return removeDomain(server.uuid, action.id);
      }
    },
    onSuccess: async (_, action) => {
      if (action.type === 'managed') setLabel('');
      if (action.type === 'custom') setCustom('');
      if (action.type === 'remove') setRemoving(null);
      await refresh();
    },
  });
  const ready = !!data?.port && !!data.target;

  return (
    <ServerContentContainer title='Subdomains'>
      <Stack>
        {query.isPending && <Loader />}
        {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
        {data && (
          <>
            {ready ? (
              <Group>
                <Text fw={600}>Current server address</Text>
                <RecordValue value={`${data.target}:${data.port}`} />
              </Group>
            ) : (
              <Alert>This server needs a public node hostname and an assigned port before you can add a domain.</Alert>
            )}
            <SimpleGrid cols={{ base: 1, md: 2 }}>
              <Card withBorder>
                <form
                  onSubmit={(event) => {
                    event.preventDefault();
                    mutation.mutate({ type: 'managed' });
                  }}
                >
                  <Stack>
                    <Title order={3}>Hosting subdomain</Title>
                    {offer ? (
                      <>
                        <Text size='sm'>
                          The panel creates the DNS record for you.{' '}
                          {offer.price > 0
                            ? `One-time price ${money(offer.price)} · Available credits ${money(data.credits)}`
                            : 'Free to request.'}
                        </Text>
                        {offers.length > 1 && (
                          <Select
                            label='Hosting domain'
                            value={offer.suffix}
                            allowDeselect={false}
                            data={offers.map((item) => item.suffix)}
                            onChange={setSuffix}
                          />
                        )}
                        <TextInput
                          label='Choose a name'
                          placeholder='survival'
                          required
                          maxLength={63}
                          description={`Your address will end in .${offer.suffix}.`}
                          value={label}
                          onChange={(event) => setLabel(event.currentTarget.value)}
                        />
                        <Group>
                          <Button
                            type='submit'
                            disabled={!ready || mutation.isPending || data.credits < offer.price}
                            loading={mutation.isPending && mutation.variables.type === 'managed'}
                          >
                            {offer.price ? `Buy for ${money(offer.price)}` : 'Request subdomain'}
                          </Button>
                        </Group>
                      </>
                    ) : (
                      <Text size='sm' c='dimmed'>
                        Managed subdomains are currently unavailable.
                      </Text>
                    )}
                  </Stack>
                </form>
              </Card>
              <Card withBorder>
                <form
                  onSubmit={(event) => {
                    event.preventDefault();
                    mutation.mutate({ type: 'custom' });
                  }}
                >
                  <Stack>
                    <Title order={3}>Use your own domain</Title>
                    <Text size='sm'>
                      Link a domain you already own for free. The panel will show the DNS records to add and verify them
                      after you save them at your provider.
                    </Text>
                    <TextInput
                      label='Your domain'
                      placeholder='play.example.com'
                      required
                      maxLength={237}
                      value={custom}
                      onChange={(event) => setCustom(event.currentTarget.value)}
                    />
                    <Group>
                      <Button
                        type='submit'
                        variant='light'
                        disabled={!ready || mutation.isPending}
                        loading={mutation.isPending && mutation.variables.type === 'custom'}
                      >
                        Get DNS instructions
                      </Button>
                    </Group>
                  </Stack>
                </form>
              </Card>
            </SimpleGrid>
            {mutation.error && <Alert color='red'>{httpErrorToHuman(mutation.error)}</Alert>}
            <Text size='sm' c='dimmed'>
              Use the hostname with your server’s assigned port. Websites that need a standard HTTPS address also need
              TLS and an HTTP reverse proxy configured for the domain.
            </Text>
            {data.domains.length > 0 && <Title order={3}>Your domains</Title>}
            {data.domains.map((domain) => {
              const active =
                domain.status === 'active' &&
                !!domain.target &&
                domain.target.toLowerCase() === data.target?.toLowerCase() &&
                !!data.port;
              const status =
                domain.status === 'unavailable'
                  ? 'Name unavailable'
                  : domain.status === 'deleting'
                    ? 'Removing'
                    : active
                      ? 'Active'
                      : domain.kind === 'custom'
                        ? 'Awaiting verification'
                        : 'DNS setup pending';
              return (
                <Card withBorder key={domain.uuid}>
                  <Stack>
                    <Group justify='space-between'>
                      <Text fw={600}>{domain.name}</Text>
                      <Badge color={active ? 'green' : domain.status === 'unavailable' ? 'red' : 'gray'}>
                        {status}
                      </Badge>
                    </Group>
                    {active && <RecordValue value={`${domain.name}:${data.port}`} />}
                    {domain.status === 'unavailable' && (
                      <Text size='sm'>
                        This name conflicts with a DNS record. Any reserved credits were returned. Choose another name.
                      </Text>
                    )}
                    {domain.kind === 'custom' && data.target && (
                      <RecordInstructions domain={domain} target={data.target} />
                    )}
                    {domain.status !== 'deleting' && (
                      <Group>
                        {domain.kind === 'custom' && (
                          <Button
                            variant='light'
                            disabled={mutation.isPending || !ready}
                            onClick={() => mutation.mutate({ type: 'verify', id: domain.uuid })}
                          >
                            Verify DNS
                          </Button>
                        )}
                        {removing === domain.uuid ? (
                          <>
                            <Text size='sm'>
                              {active && domain.kind === 'managed'
                                ? 'Removing this purchased name releases it without a refund.'
                                : 'Remove this name from your server?'}
                            </Text>
                            <Button
                              color='red'
                              disabled={mutation.isPending}
                              onClick={() => mutation.mutate({ type: 'remove', id: domain.uuid })}
                            >
                              Confirm removal
                            </Button>
                            <Button variant='subtle' onClick={() => setRemoving(null)}>
                              Keep domain
                            </Button>
                          </>
                        ) : (
                          <Button variant='subtle' color='red' onClick={() => setRemoving(domain.uuid)}>
                            Remove
                          </Button>
                        )}
                      </Group>
                    )}
                  </Stack>
                </Card>
              );
            })}
          </>
        )}
      </Stack>
    </ServerContentContainer>
  );
}

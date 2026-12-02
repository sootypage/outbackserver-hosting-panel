import { Alert, Button, Card, Group, Select, SimpleGrid, Stack, Text, TextInput } from '@mantine/core';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { Link } from 'react-router';
import { v4 as uuidv4 } from 'uuid';
import { httpErrorToHuman } from '@/api/axios.ts';
import getAllocations from '@/api/server/allocations/getAllocations.ts';
import { resourcesLabel, splitMinecraft, type Order, type Resources } from '@/api/shop.ts';
import ServerContentContainer from '@/elements/containers/ServerContentContainer.tsx';
import { useServerStore } from '@/stores/server.ts';

const fields: { key: keyof Resources; label: string; minimum: number; unit: string }[] = [
  { key: 'memory', label: 'RAM', minimum: 1024, unit: 'GB' },
  { key: 'disk', label: 'Disk', minimum: 1024, unit: 'GB' },
  { key: 'cpu', label: 'CPU', minimum: 50, unit: '%' },
];

export default function ServerSplit() {
  const server = useServerStore((state) => state.server);
  const powerState = useServerStore((state) => state.state);
  const [name, setName] = useState('');
  const [allocation, setAllocation] = useState<string | null>(null);
  const [amounts, setAmounts] = useState<Resources>({ memory: 1024, disk: 1024, cpu: 50 });
  const [order, setOrder] = useState<Order | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState('');
  const requestId = useRef<string | null>(null);
  const queryClient = useQueryClient();
  const allocations = useQuery({
    queryKey: ['split-allocations', server.uuid],
    queryFn: async () => {
      const first = await getAllocations(server.uuid, 1, undefined, 100);
      const rest = await Promise.all(
        Array.from({ length: Math.max(0, Math.ceil(first.total / first.perPage) - 1) }, (_, index) =>
          getAllocations(server.uuid, index + 2, undefined, first.perPage),
        ),
      );
      return [first, ...rest].flatMap((page) => page.data).filter((item) => !item.isPrimary);
    },
  });

  const fits = fields.every(
    ({ key, minimum }) =>
      Number.isInteger(amounts[key]) && amounts[key] >= minimum && server.limits[key] - amounts[key] >= minimum,
  );

  async function submit() {
    if (!allocation) return;
    requestId.current ??= uuidv4();
    setFailure('');
    setBusy(true);
    try {
      setOrder(await splitMinecraft(server.uuid, requestId.current, name.trim(), amounts, allocation));
      void queryClient.invalidateQueries({ queryKey: ['shop'] });
    } catch (err) {
      setFailure(httpErrorToHuman(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <ServerContentContainer title='Server Split'>
      <Card withBorder>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void submit();
          }}
        >
          <Stack>
            <Text>
              Move part of this server’s limits to a new Minecraft server on the same node. Its world and files stay on
              this server.
            </Text>
            <Text c='dimmed'>Current limits: {resourcesLabel(server.limits)}</Text>
            {powerState !== 'offline' && <Alert>Stop this server before splitting its resources.</Alert>}
            {allocations.isSuccess && !allocations.data.length && (
              <Alert>
                Assign a spare IP and port in <Link to={`/server/${server.uuidShort}/network`}>Allocations</Link> first.
              </Alert>
            )}
            {allocations.error && <Alert color='red'>{httpErrorToHuman(allocations.error)}</Alert>}
            {order ? (
              <Button component={Link} to={`/shop?order=${order.id}`} className='self-start'>
                View split status
              </Button>
            ) : (
              <>
                <TextInput
                  label='New server name'
                  required
                  maxLength={100}
                  value={name}
                  disabled={busy}
                  onChange={(event) => {
                    setName(event.currentTarget.value);
                    requestId.current = null;
                  }}
                />
                <Select
                  label='Spare IP and port'
                  placeholder='Choose a spare allocation'
                  data={allocations.data?.map((item) => ({ value: item.uuid, label: `${item.ip}:${item.port}` })) ?? []}
                  value={allocation}
                  onChange={(value) => {
                    setAllocation(value);
                    requestId.current = null;
                  }}
                  disabled={busy || !allocations.data?.length}
                  searchable
                />
                <SimpleGrid cols={{ base: 1, sm: 3 }}>
                  {fields.map(({ key, label, minimum, unit }) => (
                    <Select
                      key={key}
                      label={label}
                      data={Array.from(
                        { length: Math.max(0, Math.floor(server.limits[key] / minimum) - 1) },
                        (_, index) => ({
                          value: String((index + 1) * minimum),
                          label: `${(index + 1) * (key === 'cpu' ? minimum : 1)} ${unit}`,
                        }),
                      )}
                      value={String(amounts[key])}
                      disabled={busy}
                      onChange={(value) => {
                        if (value) setAmounts({ ...amounts, [key]: Number(value) });
                        requestId.current = null;
                      }}
                      allowDeselect={false}
                      searchable
                    />
                  ))}
                </SimpleGrid>
                {fits && (
                  <Text c='dimmed'>
                    Remaining:{' '}
                    {resourcesLabel({
                      memory: server.limits.memory - amounts.memory,
                      disk: server.limits.disk - amounts.disk,
                      cpu: server.limits.cpu - amounts.cpu,
                    })}
                  </Text>
                )}
                {!fits && <Alert>Each server needs at least 1 GB RAM, 1 GB disk, and 50% CPU.</Alert>}
                {failure && <Alert color='red'>{failure}</Alert>}
                <Group>
                  <Button
                    type='submit'
                    loading={busy}
                    disabled={powerState !== 'offline' || !allocation || !fits || name.trim().length < 3}
                  >
                    Split resources and create server
                  </Button>
                </Group>
              </>
            )}
          </Stack>
        </form>
      </Card>
    </ServerContentContainer>
  );
}

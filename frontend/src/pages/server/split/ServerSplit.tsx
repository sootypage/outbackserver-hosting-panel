import { Alert, Button, Card, Group, NumberInput, SimpleGrid, Stack, Text, TextInput } from '@mantine/core';
import { useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { Link } from 'react-router';
import { v4 as uuidv4 } from 'uuid';
import { httpErrorToHuman } from '@/api/axios.ts';
import { resourcesLabel, splitMinecraft, type Order, type Resources } from '@/api/shop.ts';
import ServerContentContainer from '@/elements/containers/ServerContentContainer.tsx';
import { useServerStore } from '@/stores/server.ts';

const fields: { key: keyof Resources; label: string; minimum: number }[] = [
  { key: 'memory', label: 'RAM (MiB)', minimum: 1024 },
  { key: 'disk', label: 'Disk (MiB)', minimum: 1024 },
  { key: 'cpu', label: 'CPU (%)', minimum: 50 },
];

export default function ServerSplit() {
  const server = useServerStore((state) => state.server);
  const powerState = useServerStore((state) => state.state);
  const [name, setName] = useState('');
  const [amounts, setAmounts] = useState<Resources>({ memory: 1024, disk: 1024, cpu: 50 });
  const [order, setOrder] = useState<Order | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState('');
  const requestId = useRef<string | null>(null);
  const queryClient = useQueryClient();

  const fits = fields.every(
    ({ key, minimum }) =>
      Number.isInteger(amounts[key]) && amounts[key] >= minimum && server.limits[key] - amounts[key] >= minimum,
  );

  async function submit() {
    requestId.current ??= uuidv4();
    setFailure('');
    setBusy(true);
    try {
      setOrder(await splitMinecraft(server.uuid, requestId.current, name.trim(), amounts));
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
                <SimpleGrid cols={{ base: 1, sm: 3 }}>
                  {fields.map(({ key, label, minimum }) => (
                    <NumberInput
                      key={key}
                      label={label}
                      allowDecimal={false}
                      min={minimum}
                      value={amounts[key]}
                      disabled={busy}
                      onChange={(value) => {
                        setAmounts({ ...amounts, [key]: Number(value) });
                        requestId.current = null;
                      }}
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
                {!fits && <Alert>Each server needs at least 1024 MiB RAM, 1024 MiB disk, and 50% CPU.</Alert>}
                {failure && <Alert color='red'>{failure}</Alert>}
                <Group>
                  <Button
                    type='submit'
                    loading={busy}
                    disabled={powerState !== 'offline' || !fits || name.trim().length < 3}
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

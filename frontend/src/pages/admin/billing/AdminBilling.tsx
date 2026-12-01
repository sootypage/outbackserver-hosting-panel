import {
  Alert,
  Badge,
  Button,
  Card,
  Group,
  Loader,
  Modal,
  NumberInput,
  Select,
  Stack,
  Table,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import {
  date,
  deleteService,
  extendService,
  getAdminBilling,
  liveService,
  serviceStatus,
  setBillingRate,
  type Service,
} from '@/api/billing.ts';
import { money } from '@/api/shop.ts';
import AdminContentContainer from '@/elements/containers/AdminContentContainer.tsx';

const key = ['admin', 'billing'];

export default function AdminBilling() {
  const query = useQuery({
    queryKey: key,
    queryFn: getAdminBilling,
    refetchInterval: ({ state }) => (state.data?.services.some((service) => service.deleting) ? 4000 : 30000),
  });
  const [selected, setSelected] = useState<{ service: Service; mode: 'extend' | 'delete' } | null>(null);
  const [days, setDays] = useState<number | string>(30);
  const [confirmation, setConfirmation] = useState('');
  const [currency, setCurrency] = useState<string | null>(null);
  const [rate, setRate] = useState<number | string>('');
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: key });
  const change = useMutation({
    mutationFn: () =>
      selected?.mode === 'extend'
        ? extendService(selected.service.uuid, Number(days))
        : deleteService(selected?.service.uuid ?? '', confirmation),
    onSuccess: async () => {
      setSelected(null);
      await refresh();
    },
  });
  const currencyChange = useMutation({
    mutationFn: () => setBillingRate(currency ?? '', Math.round(Number(rate) * 10000)),
    onSuccess: refresh,
  });
  const data = query.data;
  return (
    <AdminContentContainer title='Billing'>
      <Stack gap='lg'>
        {query.isPending && <Loader />}
        {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
        {data && (
          <>
            <Card withBorder>
              <Stack>
                <Title order={3}>Checkout currencies</Title>
                <Text c='dimmed'>
                  AUD is the base for plans, upgrades and account credits. Set how much one Australian dollar costs in
                  each additional Stripe currency. Set a rate to zero to hide that currency.
                </Text>
                <Group>
                  {data.currencies.map(([code, rate]) => (
                    <Badge key={code} variant='light'>
                      {code.toUpperCase()} {rate / 10000}
                    </Badge>
                  ))}
                </Group>
                <Group align='end'>
                  <Select
                    label='Currency'
                    value={currency}
                    data={data.supported
                      .filter((code) => code !== 'aud')
                      .map((code) => ({ value: code, label: code.toUpperCase() }))}
                    onChange={(code) => {
                      setCurrency(code);
                      setRate((data.currencies.find(([active]) => active === code)?.[1] ?? 0) / 10000);
                    }}
                  />
                  <NumberInput
                    label='Units per AUD'
                    value={rate}
                    onChange={setRate}
                    decimalScale={4}
                    min={0}
                    max={1000}
                  />
                  <Button
                    disabled={!currency || rate === ''}
                    loading={currencyChange.isPending}
                    onClick={() => currencyChange.mutate()}
                  >
                    Save currency
                  </Button>
                </Group>
                {currencyChange.error && <Alert color='red'>{httpErrorToHuman(currencyChange.error)}</Alert>}
              </Stack>
            </Card>
            <Title order={2}>Hosting services</Title>
            <Card withBorder>
              {!data.services.length ? (
                <Text c='dimmed'>No billed hosting services yet.</Text>
              ) : (
                <Table.ScrollContainer minWidth={770}>
                  <Table highlightOnHover>
                    <Table.Thead>
                      <Table.Tr>
                        {['Server', 'Status', 'Access until', 'Delete after', 'Actions'].map((col) => (
                          <Table.Th key={col}>{col}</Table.Th>
                        ))}
                      </Table.Tr>
                    </Table.Thead>
                    <Table.Tbody>
                      {data.services.map((service) => (
                        <Table.Tr key={service.uuid}>
                          <Table.Td>
                            <Text fw={600}>{service.name}</Text>
                            <Text c='dimmed' size='xs'>
                              {service.user_uuid}
                            </Text>
                          </Table.Td>
                          <Table.Td>
                            <Badge variant='light'>{serviceStatus(service)}</Badge>
                          </Table.Td>
                          <Table.Td>{service.free ? 'Free · No expiry' : date(service.access_until)}</Table.Td>
                          <Table.Td>{service.delete_after ? date(service.delete_after) : '—'}</Table.Td>
                          <Table.Td>
                            {liveService(service) && (
                              <Group gap='xs'>
                                {!service.free && (
                                  <Button
                                    size='compact-sm'
                                    variant='light'
                                    onClick={() => {
                                      change.reset();
                                      setDays(30);
                                      setSelected({ service, mode: 'extend' });
                                    }}
                                  >
                                    Extend
                                  </Button>
                                )}
                                <Button
                                  size='compact-sm'
                                  variant='subtle'
                                  color='red'
                                  onClick={() => {
                                    change.reset();
                                    setConfirmation('');
                                    setSelected({ service, mode: 'delete' });
                                  }}
                                >
                                  Delete now
                                </Button>
                              </Group>
                            )}
                          </Table.Td>
                        </Table.Tr>
                      ))}
                    </Table.Tbody>
                  </Table>
                </Table.ScrollContainer>
              )}
            </Card>
            {data.refunds.length > 0 && (
              <Alert color='orange' title='Stripe refunds to review'>
                {data.refunds.map((order) => (
                  <Text key={order.id}>
                    {order.id} · {order.name} · {money(order.amount, order.currency ?? 'usd')}
                  </Text>
                ))}
              </Alert>
            )}
          </>
        )}
      </Stack>
      <Modal opened={!!selected} onClose={() => setSelected(null)} title={selected?.service.name}>
        <Stack>
          {selected?.mode === 'extend' ? (
            <>
              <Text>
                Extend the service and reopen it if billing locked it. The customer will keep any time they already paid
                for.
              </Text>
              <NumberInput label='Extra days' min={1} max={3650} allowDecimal={false} value={days} onChange={setDays} />
            </>
          ) : (
            <>
              <Alert color='red'>This permanently deletes the server, its files, and any split servers.</Alert>
              <TextInput
                label='Type DELETE to confirm'
                value={confirmation}
                onChange={(event) => setConfirmation(event.currentTarget.value)}
              />
            </>
          )}
          {change.error && <Alert color='red'>{httpErrorToHuman(change.error)}</Alert>}
          <Button
            loading={change.isPending}
            color={selected?.mode === 'delete' ? 'red' : undefined}
            disabled={
              selected?.mode === 'delete'
                ? confirmation !== 'DELETE'
                : !Number.isInteger(Number(days)) || Number(days) < 1
            }
            onClick={() => change.mutate()}
          >
            {selected?.mode === 'delete' ? 'Delete now' : 'Extend access'}
          </Button>
        </Stack>
      </Modal>
    </AdminContentContainer>
  );
}

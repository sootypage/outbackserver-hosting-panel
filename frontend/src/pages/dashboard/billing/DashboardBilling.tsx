import {
  Alert,
  Badge,
  Button,
  Card,
  Group,
  Loader,
  Modal,
  Select,
  SimpleGrid,
  Stack,
  Table,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { v4 as uuidv4 } from 'uuid';
import { httpErrorToHuman } from '@/api/axios.ts';
import {
  changeService,
  date,
  downloadService,
  getBilling,
  liveService,
  renewService,
  serviceStatus,
  type Change,
  type Service,
} from '@/api/billing.ts';
import {
  currencyOptions,
  money,
  orderStatuses,
  pending,
  periodOptions,
  periods,
  quotedAmount,
  type BillingPeriod,
  type Currency,
  type Payment,
} from '@/api/shop.ts';
import AccountContentContainer from '@/elements/containers/AccountContentContainer.tsx';

const key = ['billing'];

function ServiceCard({
  service,
  credits,
  currencies,
  card,
}: {
  service: Service;
  credits: number;
  currencies: Currency[];
  card: boolean;
}) {
  const [action, setAction] = useState<Change | null>(null);
  const [renewing, setRenewing] = useState(false);
  const [period, setPeriod] = useState<BillingPeriod>('30_days');
  const [currency, setCurrency] = useState('aud');
  const [payment, setPayment] = useState<Payment>('credits');
  const [confirmation, setConfirmation] = useState('');
  const request = useRef<string | null>(null);
  const queryClient = useQueryClient();
  const [, setSearch] = useSearchParams();
  const refresh = () =>
    Promise.all([
      queryClient.invalidateQueries({ queryKey: key }),
      queryClient.invalidateQueries({ queryKey: ['shop'] }),
    ]);
  const change = useMutation({
    mutationFn: (data: Change) => changeService(service.uuid, data),
    onSuccess: async () => {
      setAction(null);
      await refresh();
    },
  });
  const cost = quotedAmount(
    (service.base_price ?? 0) +
      service.upgrades
        .filter((upgrade) => !upgrade.ended && !upgrade.cancel_at)
        .reduce((sum, upgrade) => sum + upgrade.price, 0),
    period,
    currency,
    currencies,
  );
  const renewal = useMutation({
    mutationFn: () => {
      request.current ??= uuidv4();
      return renewService(service.uuid, { id: request.current, period, currency, payment, amount: cost });
    },
    onSuccess: async (order) => {
      request.current = null;
      setRenewing(false);
      setSearch({ order: order.id });
      await refresh();
    },
  });
  const download = useMutation({
    mutationFn: (server: string) => downloadService(service.uuid, server),
    onSuccess: (url) => window.location.assign(url),
  });
  const life = liveService(service);
  const expiry = service.delete_after ? date(service.delete_after) : '';
  return (
    <Card withBorder>
      <Stack>
        {!!service.cancellation_credit && (
          <Alert color='teal'>
            Cancellation refunds credited to your account: {money(service.cancellation_credit)}
          </Alert>
        )}
        <Group justify='space-between'>
          <div>
            <Title order={3}>{service.name}</Title>
            <Text c='dimmed' size='sm'>
              {service.product}
            </Text>
          </div>
          <Badge color={service.is_locked || service.deleting ? 'orange' : service.deleted_at ? 'gray' : 'teal'}>
            {serviceStatus(service)}
          </Badge>
        </Group>
        {service.free ? (
          <Text c='dimmed'>Free server · No billing period</Text>
        ) : (
          <SimpleGrid cols={{ base: 1, sm: 3 }}>
            <div>
              <Text size='xs' c='dimmed'>
                Paid through
              </Text>
              <Text fw={600}>{date(service.paid_until)}</Text>
            </div>
            <div>
              <Text size='xs' c='dimmed'>
                Available until
              </Text>
              <Text fw={600}>{date(service.access_until)}</Text>
            </div>
            {expiry && (
              <div>
                <Text size='xs' c='dimmed'>
                  Scheduled deletion
                </Text>
                <Text fw={600}>{expiry}</Text>
              </div>
            )}
          </SimpleGrid>
        )}
        {life && service.is_locked && (
          <Alert color='orange' title='Server locked'>
            Renew before {expiry} or download your server files. Management and gameplay are disabled during this time.
            Deletion permanently removes the server and its data.
          </Alert>
        )}
        {service.upgrades.length > 0 && (
          <Stack gap='xs'>
            <Text fw={600}>Upgrades</Text>
            {service.upgrades.map((upgrade) => (
              <Group justify='space-between' key={upgrade.id}>
                <Text size='sm'>
                  {upgrade.name} · {money(upgrade.price)} per 30 days
                </Text>
                {upgrade.ended ? (
                  <Badge color='gray'>Ended</Badge>
                ) : upgrade.cancel_at ? (
                  <Badge color='orange'>Ends {date(upgrade.cancel_at)}</Badge>
                ) : (
                  life &&
                  !service.is_locked && (
                    <Button
                      size='compact-sm'
                      variant='subtle'
                      onClick={() => setAction({ type: 'cancel_upgrade', upgrade: upgrade.id })}
                    >
                      Cancel upgrade
                    </Button>
                  )
                )}
              </Group>
            ))}
          </Stack>
        )}
        {life && (
          <Group>
            {service.is_locked &&
              service.servers.map(([id, name]) => (
                <Button
                  key={id}
                  variant='light'
                  loading={download.isPending && download.variables === id}
                  onClick={() => download.mutate(id)}
                >
                  Download {name}
                </Button>
              ))}
            {!service.is_locked && (
              <Button component={Link} to={`/server/${service.server_uuid}`} variant='light'>
                Manage server
              </Button>
            )}
            {!service.free && (
              <Button
                onClick={() => {
                  renewal.reset();
                  setRenewing(true);
                }}
              >
                Renew
              </Button>
            )}
            {!service.free &&
              !service.is_locked &&
              (service.cancel_at ? (
                <Button variant='subtle' onClick={() => change.mutate({ type: 'undo_cancellation' })}>
                  Keep server
                </Button>
              ) : (
                <Button variant='subtle' onClick={() => setAction({ type: 'cancel' })}>
                  Cancel server
                </Button>
              ))}
            <Button
              variant='subtle'
              color='red'
              onClick={() => {
                setConfirmation('');
                setAction({ type: 'delete', confirmation: '' });
              }}
            >
              Delete now
            </Button>
          </Group>
        )}
        {download.error && <Alert color='red'>{httpErrorToHuman(download.error)}</Alert>}
        {change.error && !action && <Alert color='red'>{httpErrorToHuman(change.error)}</Alert>}
      </Stack>
      <Modal
        opened={!!action}
        onClose={() => {
          setAction(null);
          change.reset();
        }}
        title={action?.type === 'delete' ? 'Permanently delete server' : 'Schedule cancellation'}
      >
        <Stack>
          {action?.type === 'delete' ? (
            <>
              <Alert color='red'>
                This permanently deletes the server, its files, and any split servers. Download anything you need first.
              </Alert>
              <TextInput
                label='Type DELETE to confirm'
                value={confirmation}
                onChange={(event) => setConfirmation(event.currentTarget.value)}
              />
            </>
          ) : (
            <>
              <Text>
                {action?.type === 'cancel_upgrade' ? 'The extra resources' : 'Server access'} will end on{' '}
                {date(service.next_boundary)}.
              </Text>
              {action?.type === 'cancel' && (
                <>
                  <Text>
                    The server stays online until then. At cutoff, the panel credits unused prepaid time after the
                    cancellation day (UTC) to your AUD balance.
                  </Text>
                  <Text>You’ll then have 30 days to renew or download your server files before deletion.</Text>
                </>
              )}
            </>
          )}
          {change.error && <Alert color='red'>{httpErrorToHuman(change.error)}</Alert>}
          <Button
            color='red'
            loading={change.isPending}
            disabled={action?.type === 'delete' && confirmation !== 'DELETE'}
            onClick={() => {
              if (action) change.mutate(action.type === 'delete' ? { ...action, confirmation } : action);
            }}
          >
            {action?.type === 'delete' ? 'Delete now' : 'Confirm cancellation'}
          </Button>
        </Stack>
      </Modal>
      <Modal opened={renewing} onClose={() => setRenewing(false)} title={`Renew ${service.name}`}>
        <Stack>
          <Select
            label='Billing period'
            data={periodOptions}
            value={period}
            allowDeselect={false}
            onChange={(value) => {
              if (value) setPeriod(value as BillingPeriod);
              request.current = null;
            }}
          />
          <Select
            label='Currency'
            data={currencyOptions(card ? currencies : [['aud', 10000]])}
            value={currency}
            allowDeselect={false}
            onChange={(value) => {
              if (value) {
                setCurrency(value);
                if (value !== 'aud') setPayment('card');
              }
              request.current = null;
            }}
          />
          <Select
            label='Payment'
            allowDeselect={false}
            value={payment}
            data={[
              ...(currency === 'aud' ? [{ value: 'credits', label: 'Account credits' }] : []),
              ...(card ? [{ value: 'card', label: 'Stripe Checkout' }] : []),
            ]}
            onChange={(value) => {
              if (value) setPayment(value as Payment);
              request.current = null;
            }}
          />
          <Text fw={700}>Total {money(cost, currency)}</Text>
          {renewal.error && <Alert color='red'>{httpErrorToHuman(renewal.error)}</Alert>}
          <Button
            loading={renewal.isPending}
            disabled={cost <= 0 || (payment === 'credits' ? cost > credits : !card || cost < 50)}
            onClick={() => renewal.mutate()}
          >
            {payment === 'card' ? 'Continue to Stripe' : 'Pay with credits'}
          </Button>
        </Stack>
      </Modal>
    </Card>
  );
}

export default function DashboardBilling() {
  const [search] = useSearchParams();
  const query = useQuery({
    queryKey: key,
    queryFn: getBilling,
    refetchInterval: ({ state }) =>
      state.data?.orders.some(pending) || state.data?.services.some((service) => service.deleting) ? 4000 : 30000,
  });
  const data = query.data;
  const selected = data?.orders.find((order) => order.id === search.get('order'));
  return (
    <AccountContentContainer title='Billing'>
      <Stack gap='lg'>
        {query.isPending && <Loader />}
        {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
        {data && (
          <>
            <Group justify='space-between'>
              <Text c='dimmed'>Manage hosting, renewals, upgrades and purchases.</Text>
              <Badge variant='light' size='lg'>
                {money(data.credits)} in account credits
              </Badge>
            </Group>
            {selected && (
              <Alert title={orderStatuses[selected.status]}>
                <Group>
                  {selected.product} · {money(selected.amount, selected.currency ?? 'usd')}
                  {selected.checkout_url && (
                    <Button component='a' href={selected.checkout_url}>
                      Open Stripe Checkout
                    </Button>
                  )}
                </Group>
              </Alert>
            )}
            <Title order={2}>Your services</Title>
            {!data.services.length && (
              <Card withBorder>
                <Group justify='space-between'>
                  <Text>No hosting services yet.</Text>
                  <Button component={Link} to='/shop'>
                    Browse hosting plans
                  </Button>
                </Group>
              </Card>
            )}
            {data.services.map((service) => (
              <ServiceCard
                key={service.uuid}
                service={service}
                credits={data.credits}
                currencies={data.currencies}
                card={data.card_enabled}
              />
            ))}
            <Title order={2}>Purchase history</Title>
            <Card withBorder>
              {!data.orders.length && !data.domains.length ? (
                <Text c='dimmed'>No purchases yet.</Text>
              ) : (
                <Table.ScrollContainer minWidth={620}>
                  <Table highlightOnHover>
                    <Table.Thead>
                      <Table.Tr>
                        {['Purchase', 'Billing period', 'Date', 'Amount', 'Status'].map((name) => (
                          <Table.Th key={name}>{name}</Table.Th>
                        ))}
                      </Table.Tr>
                    </Table.Thead>
                    <Table.Tbody>
                      {data.orders.map((order) => (
                        <Table.Tr key={order.id}>
                          <Table.Td>
                            <Text fw={600}>{order.name}</Text>
                            <Text c='dimmed' size='sm'>
                              {[order.product, ...(order.upgrades ?? [])].join(' · ')}
                            </Text>
                          </Table.Td>
                          <Table.Td>{order.period ? periods[order.period].label : '—'}</Table.Td>
                          <Table.Td>{order.created ? date(order.created) : '—'}</Table.Td>
                          <Table.Td>{money(order.amount, order.currency ?? 'usd')}</Table.Td>
                          <Table.Td>
                            {order.checkout_url ? (
                              <Button component='a' size='compact-sm' href={order.checkout_url}>
                                Pay by card
                              </Button>
                            ) : (
                              <Badge variant='light'>{orderStatuses[order.status]}</Badge>
                            )}
                          </Table.Td>
                        </Table.Tr>
                      ))}
                      {data.domains.map(([name, amount, currency, created]) => (
                        <Table.Tr key={name + created}>
                          <Table.Td>
                            <Text fw={600}>{name}</Text>
                            <Text c='dimmed' size='sm'>
                              Hosting subdomain
                            </Text>
                          </Table.Td>
                          <Table.Td>One-time</Table.Td>
                          <Table.Td>{date(created)}</Table.Td>
                          <Table.Td>{money(amount, currency)}</Table.Td>
                          <Table.Td>
                            <Badge variant='light'>Purchased</Badge>
                          </Table.Td>
                        </Table.Tr>
                      ))}
                    </Table.Tbody>
                  </Table>
                </Table.ScrollContainer>
              )}
            </Card>
          </>
        )}
      </Stack>
    </AccountContentContainer>
  );
}

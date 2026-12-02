import {
  Alert,
  Badge,
  Button,
  Card,
  Checkbox,
  Group,
  Loader,
  Select,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { Link, useNavigate, useParams, useSearchParams } from 'react-router';
import { v4 as uuidv4 } from 'uuid';
import { httpErrorToHuman } from '@/api/axios.ts';
import {
  buyServer,
  categories,
  currencyOptions,
  getShop,
  money,
  orderStatuses,
  pending,
  periodOptions,
  quotedAmount,
  resourcesLabel,
  type CatalogProduct,
  type BillingPeriod,
  type Currency,
  type Option,
  type Order,
  type Payment,
} from '@/api/shop.ts';
import AccountContentContainer from '@/elements/containers/AccountContentContainer.tsx';

const queryKey = ['shop'];

export default function DashboardShop() {
  const { productId } = useParams();
  const [search] = useSearchParams();
  const query = useQuery({
    queryKey,
    queryFn: getShop,
    refetchInterval: ({ state }) => (state.data?.orders.some(pending) ? 3000 : false),
  });
  const data = query.data;
  const freeCategory = productId === 'free';
  const products = data?.products.filter((item) => Boolean(item.free) === freeCategory) ?? [];
  const product = data?.products.find((item) => item.id === productId);
  const orderId = search.get('order');
  const order = data?.orders.find((item) => item.id === orderId);

  return (
    <AccountContentContainer title={product?.name ?? (freeCategory ? 'Free Servers' : 'Shop')}>
      {query.isPending && <Loader aria-label='Loading shop' />}
      {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
      {data && (
        <Stack gap='lg'>
          {order ? (
            <Stack>
              <Button component={Link} variant='subtle' to='/shop' className='self-start'>
                Back to shop
              </Button>
              <OrderCard order={order} />
            </Stack>
          ) : orderId ? (
            <Alert>
              Order unavailable. <Link to='/shop'>Back to shop</Link>
            </Alert>
          ) : product ? (
            <ConfigureServer
              key={product.id}
              product={product}
              regions={data.regions}
              credits={data.credits}
              cardEnabled={data.card_enabled}
              currencies={data.currencies ?? [['aud', 10000]]}
              freeClaimed={data.free_server_claimed}
              freeSuffixes={data.free_subdomains?.map((offer) => offer.suffix) ?? []}
            />
          ) : productId && !freeCategory ? (
            <Alert>
              This product is unavailable. <Link to='/shop'>Back to shop</Link>
            </Alert>
          ) : (
            <>
              {freeCategory ? (
                <>
                  <Button component={Link} variant='subtle' to='/shop' className='self-start'>
                    Back to shop
                  </Button>
                  <Text c='dimmed'>Each account can host one free server at a time.</Text>
                  {data.free_server_claimed && (
                    <Alert>
                      You already have a free server or a claim in progress. <Link to='/billing'>View billing</Link>
                    </Alert>
                  )}
                  {!products.length && <Text>No free plans are published yet.</Text>}
                </>
              ) : (
                <Group justify='space-between'>
                  <Text c='dimmed'>Choose what you want to host.</Text>
                  <Badge variant='light'>{money(data.credits)} in account credits</Badge>
                </Group>
              )}
              <SimpleGrid cols={{ base: 1, sm: 2, xl: 3 }}>
                {products.map((item) => (
                  <Card withBorder key={item.id}>
                    <Stack align='start' h='100%'>
                      <Badge variant='light'>{categories[item.category]}</Badge>
                      <Title order={2}>{item.name}</Title>
                      {item.description && <Text c='dimmed'>{item.description}</Text>}
                      <Text mt='auto'>
                        {item.free ? 'Free' : `From ${money(Math.min(...item.plans.map((plan) => plan.price)))}`}
                      </Text>
                      <Button component={Link} to={`/shop/${item.id}`}>
                        View plans
                      </Button>
                    </Stack>
                  </Card>
                ))}
                {!freeCategory && (
                  <Card withBorder>
                    <Stack align='start' h='100%'>
                      <Badge variant='light' color='teal'>
                        Free hosting
                      </Badge>
                      <Title order={2}>Free Servers</Title>
                      <Text c='dimmed'>Host one free server on your account.</Text>
                      <Button mt='auto' component={Link} to='/shop/free'>
                        View free plans
                      </Button>
                    </Stack>
                  </Card>
                )}
              </SimpleGrid>
              {data.orders.length > 0 && (
                <Stack>
                  <Title order={2}>Your orders</Title>
                  <Button component={Link} variant='light' to='/billing' className='self-start'>
                    View billing history
                  </Button>
                </Stack>
              )}
            </>
          )}
        </Stack>
      )}
    </AccountContentContainer>
  );
}

function OrderCard({ order }: { order: Order }) {
  return (
    <Card withBorder>
      <Stack gap='xs'>
        <Group justify='space-between'>
          <Text fw={700}>{order.name}</Text>
          <Badge color={order.status === 'failed' ? 'red' : undefined}>{orderStatuses[order.status]}</Badge>
        </Group>
        <Text c='dimmed'>
          {order.product} · {order.free ? 'Free' : money(order.amount, order.currency ?? 'usd')}
        </Text>
        {order.status === 'awaiting_payment' &&
          (order.checkout_url ? (
            <Button component='a' href={order.checkout_url} className='self-start'>
              Pay by card
            </Button>
          ) : (
            <Text c='dimmed'>Creating your secure card checkout…</Text>
          ))}
        {(order.status === 'paid' || order.status === 'launching') && (
          <Text c='dimmed'>Your server will appear here when installation starts.</Text>
        )}
        {order.server && (
          <Button component={Link} to={`/server/${order.server}`} className='self-start'>
            Manage server
          </Button>
        )}
      </Stack>
    </Card>
  );
}

function ConfigureServer({
  product,
  regions,
  credits,
  cardEnabled,
  currencies,
  freeClaimed,
  freeSuffixes,
}: {
  product: CatalogProduct;
  regions: Option[];
  credits: number;
  cardEnabled: boolean;
  currencies: Currency[];
  freeClaimed: boolean;
  freeSuffixes: string[];
}) {
  const [planId, setPlanId] = useState<string | null>(null);
  const [runtimeId, setRuntimeId] = useState<string | null>(
    product.runtimes.length === 1 ? product.runtimes[0].id : null,
  );
  const [version, setVersion] = useState<string | null>(null);
  const [region, setRegion] = useState<string | null>(null);
  const [upgrades, setUpgrades] = useState<string[]>([]);
  const [name, setName] = useState('');
  const [subdomainLabel, setSubdomainLabel] = useState('');
  const [subdomainSuffix, setSubdomainSuffix] = useState<string | null>(null);
  const [review, setReview] = useState(false);
  const [payment, setPayment] = useState<Payment>('credits');
  const [period, setPeriod] = useState<BillingPeriod>('30_days');
  const [currency, setCurrency] = useState('aud');
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState('');
  const requestId = useRef<string | null>(null);
  const queryClient = useQueryClient();
  const navigate = useNavigate();

  const plan = product.plans.find((item) => item.id === planId);
  const runtime = product.runtimes.find((item) => item.id === runtimeId);
  const availableRegions = regions.filter(([id]) => product.regions.includes(id));
  const extras = product.upgrades.filter((item) => upgrades.includes(item.id));
  const total = quotedAmount(
    (plan?.price ?? 0) + extras.reduce((sum, item) => sum + item.price, 0),
    period,
    currency,
    currencies,
  );
  const canPayByCard = cardEnabled && total >= 50;
  const canPayWithCredits = currency === 'aud' && credits >= total;

  async function submit() {
    if (!plan || !runtime || !region || busy) return;
    if (product.free ? freeClaimed : payment === 'credits' ? !canPayWithCredits : !canPayByCard) return;
    requestId.current ??= uuidv4();
    setBusy(true);
    setFailure('');
    try {
      const order = await buyServer({
        id: requestId.current,
        product: product.id,
        plan: plan.id,
        runtime: runtime.id,
        version,
        region,
        upgrades,
        name: name.trim(),
        expected_amount: product.free ? 0 : total,
        payment: product.free ? 'free' : payment,
        period,
        currency,
        subdomain:
          product.free && subdomainSuffix ? { label: subdomainLabel.trim(), suffix: subdomainSuffix } : undefined,
      });
      await queryClient.invalidateQueries({ queryKey });
      navigate(`/shop?order=${order.id}`);
    } catch (err) {
      setFailure(httpErrorToHuman(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Stack gap='lg'>
      <Button component={Link} variant='subtle' to={product.free ? '/shop/free' : '/shop'} className='self-start'>
        {product.free ? 'Back to Free Servers' : 'Back to shop'}
      </Button>
      {product.description && <Text c='dimmed'>{product.description}</Text>}
      {product.free && freeClaimed && (
        <Alert>
          You already have a free server or a claim in progress. <Link to='/billing'>View billing</Link>
        </Alert>
      )}
      {!review ? (
        <>
          <Title order={2}>Plans</Title>
          <SimpleGrid cols={{ base: 1, md: 2, xl: 3 }}>
            {product.plans.map((item) => (
              <Card withBorder key={item.id}>
                <Stack align='start'>
                  <Title order={3}>{item.name}</Title>
                  <Text fw={700}>{product.free ? 'Free' : `${money(item.price)} per 30 days`}</Text>
                  <Text>{resourcesLabel(item.resources)}</Text>
                  <Text c='dimmed'>{item.snapshots} snapshot slots</Text>
                  <Button
                    variant={planId === item.id ? 'filled' : 'light'}
                    aria-pressed={planId === item.id}
                    onClick={() => setPlanId(item.id)}
                  >
                    {planId === item.id ? 'Selected' : 'Select plan'}
                  </Button>
                </Stack>
              </Card>
            ))}
          </SimpleGrid>
          {plan && (
            <Card withBorder>
              <Stack>
                <Title order={2}>Configure your server</Title>
                <SimpleGrid cols={{ base: 1, md: 2 }}>
                  <TextInput
                    label='Server name'
                    value={name}
                    onChange={(event) => setName(event.currentTarget.value)}
                    maxLength={100}
                  />
                  <Select
                    label={product.category === 'minecraft' ? 'Minecraft software' : 'Runtime'}
                    value={runtimeId}
                    data={product.runtimes.map((item) => ({ value: item.id, label: item.name }))}
                    onChange={(value) => {
                      setRuntimeId(value);
                      setVersion(null);
                    }}
                    allowDeselect={false}
                  />
                  {!!runtime?.versions.length && (
                    <Select
                      label='Version'
                      searchable
                      value={version}
                      data={runtime.versions}
                      onChange={setVersion}
                      allowDeselect={false}
                    />
                  )}
                  <Select
                    label='Server region'
                    description={
                      availableRegions.length
                        ? undefined
                        : 'No region has a compatible node available for this product.'
                    }
                    disabled={!availableRegions.length}
                    value={region}
                    data={availableRegions.map(([value, label]) => ({ value, label }))}
                    onChange={setRegion}
                    allowDeselect={false}
                  />
                </SimpleGrid>
                {!product.free && product.upgrades.length > 0 && (
                  <Stack gap='xs'>
                    <Title order={3}>Upgrades</Title>
                    <Checkbox.Group value={upgrades} onChange={setUpgrades}>
                      <Stack gap='xs'>
                        {product.upgrades.map((item) => (
                          <Checkbox
                            key={item.id}
                            value={item.id}
                            label={`${item.name} · +${money(item.price)}`}
                            description={
                              (item.extra_ports ?? 0) > 0
                                ? `${resourcesLabel(item.resources)} · ${item.extra_ports} extra port slots`
                                : resourcesLabel(item.resources)
                            }
                          />
                        ))}
                      </Stack>
                    </Checkbox.Group>
                  </Stack>
                )}
                {product.free && freeSuffixes.length > 0 && (
                  <SimpleGrid cols={{ base: 1, sm: 2 }}>
                    <Select
                      label='Free subdomain (optional)'
                      placeholder='Choose a domain'
                      clearable
                      value={subdomainSuffix}
                      data={freeSuffixes}
                      onChange={(value) => {
                        setSubdomainSuffix(value);
                        requestId.current = null;
                      }}
                    />
                    {subdomainSuffix && (
                      <TextInput
                        label='Subdomain name'
                        placeholder='survival'
                        maxLength={63}
                        value={subdomainLabel}
                        onChange={(event) => {
                          setSubdomainLabel(event.currentTarget.value);
                          requestId.current = null;
                        }}
                      />
                    )}
                  </SimpleGrid>
                )}
                {!product.free && (
                  <SimpleGrid cols={{ base: 1, sm: 2 }}>
                    <Select
                      label='Billing period'
                      data={periodOptions}
                      value={period}
                      allowDeselect={false}
                      onChange={(value) => {
                        if (value) setPeriod(value as BillingPeriod);
                        requestId.current = null;
                      }}
                    />
                    <Select
                      label='Currency'
                      data={currencyOptions(cardEnabled ? currencies : [['aud', 10000]])}
                      value={currency}
                      allowDeselect={false}
                      onChange={(value) => {
                        if (value) setCurrency(value);
                        requestId.current = null;
                      }}
                    />
                  </SimpleGrid>
                )}
                <Group justify='space-between'>
                  <Text fw={700}>{product.free ? 'Free' : `Total ${money(total, currency)}`}</Text>
                  <Button
                    disabled={
                      name.trim().length < 3 ||
                      !runtime ||
                      !region ||
                      (!!runtime.versions.length && !version) ||
                      (!!subdomainSuffix && !/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(subdomainLabel.trim())) ||
                      (product.free && freeClaimed)
                    }
                    onClick={() => {
                      setPayment(canPayWithCredits ? 'credits' : 'card');
                      setReview(true);
                    }}
                  >
                    {product.free ? 'Review free server' : 'Continue to payment'}
                  </Button>
                </Group>
              </Stack>
            </Card>
          )}
        </>
      ) : (
        <Card withBorder>
          <Stack>
            <Title order={2}>{product.free ? 'Review free server' : 'Payment'}</Title>
            {product.free && subdomainSuffix && (
              <Text>
                Subdomain {subdomainLabel.trim()}.{subdomainSuffix}
              </Text>
            )}
            <Text>
              {name} · {plan?.name} · {runtime?.name}
              {version ? ` ${version}` : ''} · {availableRegions.find(([id]) => id === region)?.[1]}
            </Text>
            {extras.map((item) => (
              <Text key={item.id}>
                {item.name} · {money(item.price)}
              </Text>
            ))}
            {product.free ? (
              <Text fw={700}>Free</Text>
            ) : (
              <>
                <Text fw={700}>Total {money(total, currency)}</Text>
                <Text c='dimmed'>
                  Prepaid for {periodOptions.find((option) => option.value === period)?.label}. Renew in Billing when
                  needed.
                </Text>
                <Select
                  label='Payment method'
                  value={payment}
                  allowDeselect={false}
                  data={[
                    {
                      value: 'credits',
                      label: `Account credits (${money(credits)} available)`,
                      disabled: !canPayWithCredits,
                    },
                    { value: 'card', label: 'Credit or debit card', disabled: !canPayByCard },
                  ]}
                  onChange={(value) => {
                    if (value === 'credits' || value === 'card') setPayment(value);
                  }}
                />
                {!canPayByCard && !canPayWithCredits && <Alert>No payment method is available for this order.</Alert>}
              </>
            )}
            {failure && <Alert color='red'>{failure}</Alert>}
            <Group>
              <Button variant='default' disabled={busy} onClick={() => setReview(false)}>
                Edit server
              </Button>
              <Button
                loading={busy}
                disabled={product.free ? freeClaimed : payment === 'card' ? !canPayByCard : !canPayWithCredits}
                onClick={submit}
              >
                {product.free ? 'Claim free server' : payment === 'card' ? 'Create card checkout' : 'Pay with credits'}
              </Button>
            </Group>
          </Stack>
        </Card>
      )}
    </Stack>
  );
}

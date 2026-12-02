import {
  Alert,
  Badge,
  Button,
  Card,
  Group,
  Loader,
  MultiSelect,
  NumberInput,
  Select,
  SimpleGrid,
  Stack,
  Switch,
  Text,
  Textarea,
  TextInput,
  Title,
} from '@mantine/core';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { v4 as uuidv4 } from 'uuid';
import { httpErrorToHuman } from '@/api/axios.ts';
import {
  adjustShopCredit,
  categories,
  getAdminShop,
  money,
  orderStatuses,
  saveShopProduct,
  type AdminProduct,
  type AdminRuntime,
  type Category,
  type Egg,
  type Option,
  type Resources,
  type Upgrade,
} from '@/api/shop.ts';
import AdminContentContainer from '@/elements/containers/AdminContentContainer.tsx';

const queryKey = ['admin', 'shop'];

const blankRuntime = (): AdminRuntime => ({
  id: uuidv4(),
  name: '',
  egg: '',
  image: '',
  startup: '',
  versions: [],
  version_variable: null,
});

const blankProduct = (): AdminProduct => ({
  name: '',
  description: '',
  category: 'game',
  free: false,
  active: false,
  regions: [],
  plans: [
    {
      id: uuidv4(),
      name: 'Starter',
      price: 500,
      snapshots: 2,
      databases: 0,
      resources: { memory: 2048, disk: 10240, cpu: 100 },
    },
  ],
  upgrades: [],
  runtimes: [blankRuntime()],
});

const blankFreeProduct = (): AdminProduct => {
  const product = blankProduct();
  return { ...product, free: true, plans: product.plans.map((plan) => ({ ...plan, price: 0 })) };
};

const updateItem = <T extends { id: string }>(items: T[], id: string, update: Partial<NoInfer<T>>) =>
  items.map((item) => (item.id === id ? { ...item, ...update } : item));

const number = (value: string | number) => (value === '' ? 0 : Number(value));

export default function AdminShop() {
  const query = useQuery({ queryKey, queryFn: getAdminShop });
  const [editing, setEditing] = useState<{ id: string; product: AdminProduct } | null>(null);
  const data = query.data;

  return (
    <AdminContentContainer title='Shop'>
      {query.isPending && <Loader aria-label='Loading shop administration' />}
      {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
      {data && (
        <Stack gap='xl'>
          {editing ? (
            <ProductEditor
              key={editing.id}
              {...editing}
              eggs={data.eggs}
              regions={data.regions}
              close={() => setEditing(null)}
            />
          ) : (
            <>
              <Group justify='space-between'>
                <Title order={2}>Products</Title>
                <Button onClick={() => setEditing({ id: uuidv4(), product: blankProduct() })}>Add product</Button>
              </Group>
              {!data.products.some(([, product]) => !product.free) && (
                <Text c='dimmed'>Add a product, then select its eggs, regions, and plans.</Text>
              )}
              {data.products
                .filter(([, product]) => !product.free)
                .map(([id, product]) => (
                  <Card withBorder key={id}>
                    <Group justify='space-between'>
                      <Stack gap={2}>
                        <Group>
                          <Text fw={700}>{product.name}</Text>
                          <Badge color={product.active ? 'green' : 'gray'}>
                            {product.active ? 'Published' : 'Draft'}
                          </Badge>
                        </Group>
                        <Text c='dimmed'>
                          {categories[product.category]} · {product.plans.length} plans
                        </Text>
                      </Stack>
                      <Button variant='light' onClick={() => setEditing({ id, product })}>
                        Edit product
                      </Button>
                    </Group>
                  </Card>
                ))}
              <Group justify='space-between'>
                <Title order={2}>Free Servers</Title>
                <Button onClick={() => setEditing({ id: uuidv4(), product: blankFreeProduct() })}>
                  Add free product
                </Button>
              </Group>
              {!data.products.some(([, product]) => product.free) && (
                <Text c='dimmed'>Add a free game or hosting product to publish its plans here.</Text>
              )}
              {data.products
                .filter(([, product]) => product.free)
                .map(([id, product]) => (
                  <Card withBorder key={id}>
                    <Group justify='space-between'>
                      <Stack gap={2}>
                        <Group>
                          <Text fw={700}>{product.name}</Text>
                          <Badge color={product.active ? 'green' : 'gray'}>
                            {product.active ? 'Published' : 'Draft'}
                          </Badge>
                        </Group>
                        <Text c='dimmed'>
                          {categories[product.category]} · {product.plans.length} plans
                        </Text>
                      </Stack>
                      <Group>
                        <Button variant='light' onClick={() => setEditing({ id, product })}>
                          Edit product
                        </Button>
                        <Button
                          onClick={() =>
                            setEditing({
                              id,
                              product: {
                                ...product,
                                plans: [...product.plans, { ...blankFreeProduct().plans[0], name: '' }],
                              },
                            })
                          }
                        >
                          Add plan
                        </Button>
                      </Group>
                    </Group>
                  </Card>
                ))}
              <CreditEditor />
              <Stack>
                <Title order={2}>Recent orders</Title>
                {data.orders.length === 0 && <Text c='dimmed'>No orders yet.</Text>}
                {data.orders.map((order) => (
                  <Card withBorder key={order.id}>
                    <Group justify='space-between'>
                      <div>
                        <Text fw={700}>
                          {order.name} · {money(order.amount)}
                        </Text>
                        <Text size='sm' c='dimmed'>
                          {order.product} · User {order.user}
                        </Text>
                        <Text size='xs' c='dimmed'>
                          Order {order.id}
                        </Text>
                      </div>
                      <Badge>{orderStatuses[order.status]}</Badge>
                    </Group>
                  </Card>
                ))}
              </Stack>
            </>
          )}
        </Stack>
      )}
    </AdminContentContainer>
  );
}

function ProductEditor({
  id,
  product: initial,
  eggs,
  regions,
  close,
}: {
  id: string;
  product: AdminProduct;
  eggs: Egg[];
  regions: Option[];
  close: () => void;
}) {
  const queryClient = useQueryClient();
  const [product, setProduct] = useState(initial);
  const [failure, setFailure] = useState('');
  const [busy, setBusy] = useState(false);
  const patch = (values: Partial<AdminProduct>) => setProduct((current) => ({ ...current, ...values }));

  async function save() {
    setBusy(true);
    setFailure('');
    try {
      await saveShopProduct(
        id,
        product.free
          ? {
              ...product,
              plans: product.plans.map((plan) => ({ ...plan, price: 0 })),
            }
          : product,
      );
      await queryClient.invalidateQueries({ queryKey });
      void queryClient.invalidateQueries({ queryKey: ['shop'] });
      close();
    } catch (err) {
      setFailure(httpErrorToHuman(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <Stack gap='lg'>
        <Title order={2}>Product details</Title>
        <SimpleGrid cols={{ base: 1, md: 2 }}>
          <TextInput
            label='Product name'
            required
            value={product.name}
            onChange={(event) => patch({ name: event.currentTarget.value })}
          />
          <Select
            label='Server type'
            allowDeselect={false}
            value={product.category}
            data={Object.entries(categories).map(([value, label]) => ({ value, label }))}
            onChange={(value) => {
              if (value && value in categories) patch({ category: value as Category });
            }}
          />
        </SimpleGrid>
        <Textarea
          label='Description'
          value={product.description}
          maxLength={1000}
          onChange={(event) => patch({ description: event.currentTarget.value })}
        />
        <MultiSelect
          label='Available regions'
          data={regions.map(([value, label]) => ({ value, label }))}
          value={product.regions}
          onChange={(values) => patch({ regions: values })}
          searchable
        />
        <Switch
          label='List under Free Servers'
          description='Sets each plan price to zero and hides upgrades for this product. Each account can host one free server at a time.'
          checked={product.free}
          onChange={(event) => patch({ free: event.currentTarget.checked })}
        />
        <Switch
          label='Publish in shop'
          checked={product.active}
          onChange={(event) => patch({ active: event.currentTarget.checked })}
        />

        <Group justify='space-between'>
          <Title order={2}>Plans</Title>
          <Button
            variant='light'
            onClick={() => patch({ plans: [...product.plans, { ...blankProduct().plans[0], name: '' }] })}
          >
            Add plan
          </Button>
        </Group>
        {product.plans.map((plan) => (
          <Card withBorder key={plan.id}>
            <Stack>
              <OfferFields
                item={plan}
                free={product.free}
                changes={(values) => patch({ plans: updateItem(product.plans, plan.id, values) })}
              />
              <NumberInput
                label='Snapshot slots'
                min={0}
                max={100}
                allowDecimal={false}
                value={plan.snapshots}
                onChange={(value) => patch({ plans: updateItem(product.plans, plan.id, { snapshots: number(value) }) })}
              />
              <NumberInput
                label='Database slots'
                min={0}
                max={100}
                allowDecimal={false}
                value={plan.databases ?? 0}
                onChange={(value) => patch({ plans: updateItem(product.plans, plan.id, { databases: number(value) }) })}
              />
              <Button
                className='self-start'
                variant='subtle'
                color='red'
                disabled={product.plans.length === 1}
                onClick={() => patch({ plans: product.plans.filter((item) => item.id !== plan.id) })}
              >
                Remove plan
              </Button>
            </Stack>
          </Card>
        ))}

        {!product.free && (
          <>
            <Group justify='space-between'>
              <Title order={2}>Upgrades</Title>
              <Button
                variant='light'
                onClick={() =>
                  patch({
                    upgrades: [
                      ...product.upgrades,
                      {
                        id: uuidv4(),
                        name: '',
                        price: 0,
                        resources: { memory: 0, disk: 0, cpu: 0 },
                      },
                    ],
                  })
                }
              >
                Add upgrade
              </Button>
            </Group>
            {product.upgrades.map((upgrade) => (
              <Card withBorder key={upgrade.id}>
                <Stack>
                  <OfferFields
                    item={upgrade}
                    changes={(values) => patch({ upgrades: updateItem(product.upgrades, upgrade.id, values) })}
                  />
                  <NumberInput
                    label='Extra ports'
                    description='Adds this many allocation slots. Customers assign the ports from the node’s available pool.'
                    min={0}
                    max={20}
                    allowDecimal={false}
                    value={upgrade.extra_ports ?? 0}
                    onChange={(value) =>
                      patch({ upgrades: updateItem(product.upgrades, upgrade.id, { extra_ports: number(value) }) })
                    }
                  />
                  <Button
                    className='self-start'
                    variant='subtle'
                    color='red'
                    onClick={() => patch({ upgrades: product.upgrades.filter((item) => item.id !== upgrade.id) })}
                  >
                    Remove upgrade
                  </Button>
                </Stack>
              </Card>
            ))}
          </>
        )}

        <Group justify='space-between'>
          <Title order={2}>Runtimes</Title>
          <Button variant='light' onClick={() => patch({ runtimes: [...product.runtimes, blankRuntime()] })}>
            Add runtime
          </Button>
        </Group>
        <Text c='dimmed'>
          Link each runtime to a configured egg. For Minecraft, add a runtime per server type and list the versions its
          egg can install.
        </Text>
        {product.runtimes.map((runtime) => (
          <Card withBorder key={runtime.id}>
            <Stack>
              <RuntimeFields
                runtime={runtime}
                eggs={eggs}
                changes={(values) => patch({ runtimes: updateItem(product.runtimes, runtime.id, values) })}
              />
              <Button
                className='self-start'
                variant='subtle'
                color='red'
                disabled={product.runtimes.length === 1}
                onClick={() => patch({ runtimes: product.runtimes.filter((item) => item.id !== runtime.id) })}
              >
                Remove runtime
              </Button>
            </Stack>
          </Card>
        ))}
        {failure && <Alert color='red'>{failure}</Alert>}
        <Group>
          <Button variant='default' disabled={busy} onClick={close}>
            Cancel
          </Button>
          <Button type='submit' loading={busy}>
            Save product
          </Button>
        </Group>
      </Stack>
    </form>
  );
}

function OfferFields({
  item,
  changes,
  free = false,
}: {
  item: Upgrade;
  changes: (values: Partial<Upgrade>) => void;
  free?: boolean;
}) {
  const resourceFields: [keyof Resources, string][] = [
    ['memory', 'RAM (GB)'],
    ['disk', 'Disk (GB)'],
    ['cpu', 'CPU (%)'],
  ];
  return (
    <>
      <SimpleGrid cols={{ base: 1, md: 2 }}>
        <TextInput
          label='Name'
          required
          value={item.name}
          onChange={(event) => changes({ name: event.currentTarget.value })}
        />
        {!free && (
          <NumberInput
            label='30-day price (AUD)'
            min={0}
            decimalScale={2}
            step={0.5}
            value={item.price / 100}
            onChange={(value) => changes({ price: Math.round(number(value) * 100) })}
          />
        )}
      </SimpleGrid>
      <SimpleGrid cols={{ base: 1, sm: 3 }}>
        {resourceFields.map(([key, label]) => (
          <NumberInput
            key={key}
            label={label}
            value={key === 'cpu' ? item.resources[key] : item.resources[key] / 1024}
            min={0}
            allowDecimal={key !== 'cpu'}
            onChange={(value) =>
              changes({
                resources: { ...item.resources, [key]: Math.round(number(value) * (key === 'cpu' ? 1 : 1024)) },
              })
            }
          />
        ))}
      </SimpleGrid>
    </>
  );
}

function RuntimeFields({
  runtime,
  eggs,
  changes,
}: {
  runtime: AdminRuntime;
  eggs: Egg[];
  changes: (values: Partial<AdminRuntime>) => void;
}) {
  const egg = eggs.find(([id]) => id === runtime.egg);
  const options = (entries?: Record<string, string>) =>
    Object.entries(entries ?? {}).map(([label, value]) => ({
      value,
      label: label === value ? value : `${label} · ${value}`,
    }));
  return (
    <Stack>
      <SimpleGrid cols={{ base: 1, md: 2 }}>
        <TextInput
          label='Runtime name'
          placeholder='Paper, Fabric, Forge, NeoForge…'
          required
          value={runtime.name}
          onChange={(event) => changes({ name: event.currentTarget.value })}
        />
        <Select
          label='Egg'
          searchable
          data={eggs.map(([value, label]) => ({ value, label: `${label} · ${value.slice(0, 8)}` }))}
          value={runtime.egg || null}
          onChange={(value) => {
            const selected = eggs.find(([id]) => id === value);
            changes({
              egg: value ?? '',
              image: Object.values(selected?.[2] ?? {})[0] ?? '',
              startup: Object.values(selected?.[3] ?? {})[0] ?? '',
            });
          }}
        />
        <Select
          label='Docker image'
          disabled={!egg}
          data={options(egg?.[2])}
          value={runtime.image || null}
          onChange={(value) => changes({ image: value ?? '' })}
        />
        <Select
          label='Startup command'
          disabled={!egg}
          data={options(egg?.[3])}
          value={runtime.startup || null}
          onChange={(value) => changes({ startup: value ?? '' })}
        />
        <TextInput
          label='Egg version variable'
          placeholder='MINECRAFT_VERSION'
          value={runtime.version_variable ?? ''}
          onChange={(event) => changes({ version_variable: event.currentTarget.value || null })}
        />
        <TextInput
          label='Supported versions (comma-separated)'
          placeholder='1.21.11, 1.21.10'
          defaultValue={runtime.versions.join(', ')}
          onChange={(event) =>
            changes({
              versions: [
                ...new Set(
                  event.currentTarget.value
                    .split(',')
                    .map((value) => value.trim())
                    .filter(Boolean),
                ),
              ],
            })
          }
        />
      </SimpleGrid>
    </Stack>
  );
}

function CreditEditor() {
  const [user, setUser] = useState('');
  const [amount, setAmount] = useState(0);
  const [message, setMessage] = useState<{ text: string; error: boolean }>();
  const [busy, setBusy] = useState(false);
  const requestId = useRef<string | null>(null);
  const queryClient = useQueryClient();

  async function adjust() {
    requestId.current ??= uuidv4();
    setBusy(true);
    setMessage(undefined);
    try {
      const balance = await adjustShopCredit(requestId.current, user.trim(), amount);
      setMessage({ text: `New balance: ${money(balance)}`, error: false });
      setAmount(0);
      requestId.current = null;
      void queryClient.invalidateQueries({ queryKey: ['shop'] });
    } catch (error) {
      setMessage({ text: httpErrorToHuman(error), error: true });
    } finally {
      setBusy(false);
    }
  }

  return (
    <Card withBorder>
      <Stack>
        <Title order={2}>Account credits</Title>
        <SimpleGrid cols={{ base: 1, md: 2 }}>
          <TextInput
            label='User UUID'
            value={user}
            disabled={busy}
            onChange={(event) => {
              setUser(event.currentTarget.value);
              requestId.current = null;
            }}
          />
          <NumberInput
            label='Adjustment (AUD)'
            description='Use a negative amount to remove credits.'
            decimalScale={2}
            value={amount / 100}
            disabled={busy}
            onChange={(value) => {
              setAmount(Math.round(number(value) * 100));
              requestId.current = null;
            }}
          />
        </SimpleGrid>
        {message && <Alert color={message.error ? 'red' : 'green'}>{message.text}</Alert>}
        <Button className='self-start' loading={busy} disabled={!user.trim() || !amount} onClick={adjust}>
          Adjust balance
        </Button>
      </Stack>
    </Card>
  );
}

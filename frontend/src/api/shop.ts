import { axiosInstance } from '@/api/axios.ts';

export type Category = 'minecraft' | 'game' | 'discord_bot' | 'website';
export type Option = [id: string, name: string];
export type Resources = { memory: number; disk: number; cpu: number };
export type Upgrade = { id: string; name: string; price: number; resources: Resources; extra_ports?: number };
export type Plan = Upgrade & { snapshots: number; databases?: number };
export type Runtime = { id: string; name: string; versions: string[] };
export type AdminRuntime = Runtime & { egg: string; image: string; startup: string; version_variable: string | null };
export type Product<R extends Runtime = Runtime> = {
  name: string;
  description: string;
  category: Category;
  free: boolean;
  plans: Plan[];
  upgrades: Upgrade[];
  runtimes: R[];
  regions: string[];
};
export type AdminProduct = Product<AdminRuntime> & { active: boolean };
export type CatalogProduct = Product & { id: string };
export type Order = {
  id: string;
  name: string;
  product: string;
  amount: number;
  free?: boolean;
  status: 'awaiting_payment' | 'paid' | 'launching' | 'complete' | 'expired' | 'failed' | 'refund_required';
  currency?: string;
  created?: string;
  period?: BillingPeriod;
  upgrades?: string[];
  server: string | null;
  checkout_url: string | null;
};
export type Egg = [id: string, name: string, images: Record<string, string>, commands: Record<string, string>];
export type Payment = 'card' | 'credits';
export type BillingPeriod = '30_days' | '3_months' | '6_months' | '1_year';
export type Currency = [code: string, rate: number];
export const periods: Record<BillingPeriod, { label: string; cycles: number }> = {
  '30_days': { label: '30 days', cycles: 1 },
  '3_months': { label: '3 months', cycles: 3 },
  '6_months': { label: '6 months', cycles: 6 },
  '1_year': { label: '1 year', cycles: 12 },
};
export const periodOptions = Object.entries(periods).map(([value, { label }]) => ({ value, label }));
export const currencyOptions = (rates: Currency[]) => rates.map(([value]) => ({ value, label: value.toUpperCase() }));
export const quotedAmount = (amount: number, period: BillingPeriod, currency: string, rates: Currency[]) =>
  Math.round((amount * periods[period].cycles * (rates.find(([code]) => code === currency)?.[1] ?? 0)) / 10000);

export const categories: Record<Category, string> = {
  minecraft: 'Minecraft',
  game: 'Game server',
  discord_bot: 'Discord bot',
  website: 'Website',
};

export const money = (cents: number, currency = 'aud') =>
  new Intl.NumberFormat('en-AU', {
    style: 'currency',
    currency: currency.toUpperCase(),
    currencyDisplay: 'code',
  }).format(cents / 100);
export const resourcesLabel = ({ memory, disk, cpu }: Resources) =>
  `${(memory / 1024).toLocaleString()} GB RAM · ${(disk / 1024).toLocaleString()} GB disk · ${cpu}% CPU`;
export const pending = (order: Order) => ['awaiting_payment', 'paid', 'launching'].includes(order.status);

export const orderStatuses: Record<Order['status'], string> = {
  awaiting_payment: 'Awaiting payment',
  paid: 'Provisioning queued',
  launching: 'Starting installation',
  complete: 'Server created',
  expired: 'Checkout expired',
  failed: 'Could not provision',
  refund_required: 'Refund pending review',
};

export async function getShop() {
  const { data } = await axiosInstance.get<{
    regions: Option[];
    products: CatalogProduct[];
    orders: Order[];
    credits: number;
    free_server_claimed: boolean;
    free_subdomains?: { suffix: string; price: number }[];
    card_enabled: boolean;
    currencies: Currency[];
  }>('/api/client/shop');
  return data;
}

export async function buyServer(purchase: {
  id: string;
  product: string;
  plan: string;
  runtime: string;
  version: string | null;
  region: string;
  upgrades: string[];
  name: string;
  expected_amount: number;
  payment: Payment | 'free';
  period: BillingPeriod;
  currency: string;
  subdomain?: { label: string; suffix: string };
}) {
  return (await axiosInstance.post<Order>('/api/client/shop/orders', purchase)).data;
}

export async function getAdminShop() {
  const { data } = await axiosInstance.get<{
    products: [string, AdminProduct][];
    regions: Option[];
    eggs: Egg[];
    orders: (Order & { user: string })[];
  }>('/api/admin/shop');
  return data;
}

export async function saveShopProduct(id: string, product: AdminProduct) {
  await axiosInstance.put(`/api/admin/shop/products/${id}`, product);
}

export async function adjustShopCredit(id: string, user: string, amount: number) {
  return (await axiosInstance.post<{ credits: number }>('/api/admin/shop/credits', { id, user, amount })).data.credits;
}

export async function splitMinecraft(
  server: string,
  id: string,
  name: string,
  resources: Resources,
  allocation: string,
) {
  return (await axiosInstance.post<Order>(`/api/client/servers/${server}/split`, { id, name, resources, allocation }))
    .data;
}

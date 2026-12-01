import type { BillingPeriod, Currency, Order, Payment } from '@/api/shop.ts';
import { axiosInstance } from '@/api/axios.ts';

export type Service = {
  uuid: string;
  name: string;
  product: string;
  user_uuid: string;
  server_uuid: string | null;
  servers: [id: string, name: string][];
  base_price: number | null;
  free?: boolean;
  paid_until: string | null;
  access_until: string | null;
  next_boundary: string | null;
  cancel_at: string | null;
  locked_at: string | null;
  delete_after: string | null;
  deleted_at: string | null;
  deleting: boolean;
  is_locked: boolean;
  cancellation_credit?: number;
  upgrades: { id: string; name: string; price: number; cancel_at: string | null; ended: boolean }[];
};
export type Change =
  | { type: 'cancel' | 'undo_cancellation' }
  | { type: 'cancel_upgrade'; upgrade: string }
  | { type: 'delete'; confirmation: string };
export type Renewal = { id: string; period: BillingPeriod; currency: string; amount: number; payment: Payment };
export const date = (value: string | null) =>
  value ? new Date(value).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) : '—';
export const serviceStatus = (service: Service) =>
  service.deleted_at
    ? 'Deleted'
    : service.deleting
      ? 'Deleting'
      : service.is_locked
        ? 'Download only'
        : service.cancel_at
          ? 'Cancellation scheduled'
          : 'Active';
export const liveService = (service: Service) => !!service.server_uuid && !service.deleted_at && !service.deleting;

export async function getBilling() {
  return (
    await axiosInstance.get<{
      services: Service[];
      orders: Order[];
      domains: [string, number, string, string][];
      credits: number;
      currencies: Currency[];
      card_enabled: boolean;
    }>('/api/client/billing')
  ).data;
}
export async function changeService(id: string, change: Change) {
  await axiosInstance.post(`/api/client/billing/${id}`, change);
}
export async function renewService(id: string, renewal: Renewal) {
  return (await axiosInstance.post<Order>(`/api/client/billing/${id}/renew`, renewal)).data;
}
export async function downloadService(id: string, server: string) {
  return (await axiosInstance.get<{ url: string }>(`/api/client/billing/${id}/download/${server}`)).data.url;
}
export async function getAdminBilling() {
  return (
    await axiosInstance.get<{ services: Service[]; currencies: Currency[]; supported: string[]; refunds: Order[] }>(
      '/api/admin/billing',
    )
  ).data;
}
export async function extendService(id: string, days: number) {
  await axiosInstance.post(`/api/admin/billing/${id}/extend`, { days });
}
export async function deleteService(id: string, confirmation: string) {
  await axiosInstance.post(`/api/admin/billing/${id}/delete`, { type: 'delete', confirmation });
}
export async function setBillingRate(code: string, rate: number) {
  await axiosInstance.post('/api/admin/billing/currencies', { code, rate });
}

import { axiosInstance } from '@/api/axios.ts';

export type DnsSettings = {
  zone_id: string;
  zone_name: string;
  suffix: string;
  price: number;
  enabled: boolean;
};

export type Domain = {
  uuid: string;
  name: string;
  kind: 'managed' | 'custom';
  status: 'pending' | 'active' | 'unavailable' | 'deleting';
  target: string | null;
};

export type DomainRequest =
  | { kind: 'managed'; label: string; expected_price: number }
  | { kind: 'custom'; name: string };

export async function getAdminDns() {
  return (
    await axiosInstance.get<{
      configuration: DnsSettings | null;
      nodes: [id: string, name: string, hostname: string][];
    }>('/api/admin/dns')
  ).data;
}

export async function saveDns(config: Omit<DnsSettings, 'zone_name'> & { token: string }) {
  await axiosInstance.put('/api/admin/dns', config);
}

export async function publishNodeDns(node: string, ip: string) {
  return (
    await axiosInstance.post<{ name: string; type: string; target: string }>(`/api/admin/dns/nodes/${node}`, { ip })
  ).data;
}

const path = (server: string) => `/api/client/servers/${server}/subdomains`;

export async function getDomains(server: string) {
  return (
    await axiosInstance.get<{
      domains: Domain[];
      credits: number;
      offer: { suffix: string; price: number } | null;
      target: string | null;
      port: number | null;
    }>(path(server))
  ).data;
}

export async function addDomain(server: string, request: DomainRequest) {
  await axiosInstance.post<Domain>(path(server), request);
}

export async function removeDomain(server: string, id: string) {
  await axiosInstance.delete(`${path(server)}/${id}`);
}

export async function verifyDomain(server: string, id: string) {
  await axiosInstance.post<Domain>(`${path(server)}/${id}/verify`);
}

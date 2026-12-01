import { axiosInstance } from '@/api/axios.ts';

export type ReleaseTarget = {
  target: string;
  name: string;
  component: 'panel' | 'wings' | 'db-agent';
  current: string | null;
  runner_configured: boolean;
  release: { tag: string; image: string; url: string } | null;
  job: { tag: string; status: 'queued' | 'running' | 'applied' | 'failed' } | null;
};
type ReleaseOverview = { repository: string | null; targets: ReleaseTarget[] };
export const releasesKey = ['admin', 'hosting-releases'];
export async function getReleases() {
  return (await axiosInstance.get<ReleaseOverview>('/api/admin/releases')).data;
}
export async function checkReleases() {
  return (await axiosInstance.post<ReleaseOverview>('/api/admin/releases/check')).data;
}
export async function installRelease(target: string, tag: string) {
  await axiosInstance.post('/api/admin/releases/install', { target, tag });
}

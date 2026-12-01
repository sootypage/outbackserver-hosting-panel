import { useQuery } from '@tanstack/react-query';
import { useEffect } from 'react';
import { getReleases, releasesKey } from '@/api/releases.ts';
import { useAdminCan } from '@/plugins/usePermissions.ts';
import { useToast } from '@/providers/ToastProvider.tsx';

export default function HostingUpdateNotice() {
  const canReadUpdates = useAdminCan('stats.read');
  const { addToast } = useToast();
  const releases = useQuery({
    queryKey: releasesKey,
    queryFn: getReleases,
    enabled: canReadUpdates,
    refetchInterval: 60000,
  });

  useEffect(() => {
    if (!canReadUpdates) return;
    const available = releases.data?.targets.filter((target) => target.release) ?? [];
    if (!available.length) return;
    const identity = available
      .map((target) => `${target.target}=${target.release?.tag}`)
      .sort()
      .join(',');
    try {
      if (sessionStorage.getItem('outback:seen-updates') === identity) return;
      sessionStorage.setItem('outback:seen-updates', identity);
    } catch {
      // The current window can still display the update notification.
    }
    addToast(
      `Update available for ${available.length} ${available.length === 1 ? 'service' : 'services'}. Open Admin → Updates.`,
      'info',
    );
  }, [canReadUpdates, releases.data, addToast]);

  return null;
}

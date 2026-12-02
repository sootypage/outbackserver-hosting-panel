import { Alert, Button, Card, Loader, Select, Stack, Text, Title } from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import AdminContentContainer from '@/elements/containers/AdminContentContainer.tsx';

const key = ['admin', 'discord'];
const events = {
  server_purchase: 'Paid server provisioned',
  server_delete: 'Server deleted',
  ticket_create: 'Support ticket opened',
} as const;
type Event = keyof typeof events;
type Guild = { id: string; name: string };
type Channel = { id: string; name: string; type: number };

function ChannelForm({
  guild,
  initial,
  available,
}: {
  guild: Guild;
  initial: Partial<Record<Event, string>>;
  available: Channel[];
}) {
  const client = useQueryClient();
  const [channels, setChannels] = useState({
    server_purchase: initial.server_purchase ?? '',
    server_delete: initial.server_delete ?? '',
    ticket_create: initial.ticket_create ?? '',
  });
  const options = available.map((channel) => ({
    value: channel.id,
    label: `#${channel.name}${channel.type === 5 ? ' (announcement)' : ''}`,
  }));
  const save = useMutation({
    mutationFn: () => axiosInstance.put(`/api/admin/discord/guilds/${guild.id}`, channels),
    onSuccess: () => client.invalidateQueries({ queryKey: [...key, guild.id] }),
  });
  return (
    <Card withBorder>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save.mutate();
        }}
      >
        <Stack>
          <Title order={3}>{guild.name}</Title>
          <Text>
            Choose a channel for each notification. Clear a field to disable notifications for that event in this
            server.
          </Text>
          {available.length === 0 && (
            <Alert>This server has no text or announcement channels available to the bot.</Alert>
          )}
          {(Object.keys(events) as Event[]).map((event) => {
            const value = channels[event];
            const choices =
              value && !options.some((option) => option.value === value)
                ? [...options, { value, label: 'Unavailable channel' }]
                : options;
            return (
              <Select
                key={event}
                label={events[event]}
                placeholder='Choose a Discord channel'
                data={choices}
                searchable
                clearable
                value={value || null}
                onChange={(channel) => setChannels({ ...channels, [event]: channel ?? '' })}
              />
            );
          })}
          {save.error && <Alert color='red'>{httpErrorToHuman(save.error)}</Alert>}
          {save.isSuccess && <Alert color='green'>Channels saved for {guild.name}.</Alert>}
          <Button type='submit' className='self-start' loading={save.isPending}>
            Save channels
          </Button>
        </Stack>
      </form>
    </Card>
  );
}

export default function AdminDiscord() {
  const [selected, setSelected] = useState<string | null>(null);
  const query = useQuery({
    queryKey: key,
    queryFn: async () => (await axiosInstance.get<{ configured: boolean; guilds: Guild[] }>('/api/admin/discord')).data,
  });
  const guilds = query.data?.guilds ?? [];
  const guild = guilds.find((item) => item.id === selected) ?? guilds[0];
  const channels = useQuery({
    queryKey: [...key, guild?.id],
    queryFn: async () =>
      (
        await axiosInstance.get<{ channels: Partial<Record<Event, string>>; available: Channel[] }>(
          `/api/admin/discord/guilds/${guild.id}`,
        )
      ).data,
    enabled: !!guild?.id,
  });
  return (
    <AdminContentContainer title='Discord'>
      <Stack>
        {query.isPending && <Loader aria-label='Loading Discord servers' />}
        {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
        {query.data && !query.data.configured && (
          <Alert>Set the Discord bot credentials in the installation’s environment to enable the integration.</Alert>
        )}
        {query.data?.configured && guilds.length === 0 && (
          <Alert>Invite the bot to a Discord server to configure its channels.</Alert>
        )}
        {guild && (
          <>
            <Select
              label='Discord server'
              searchable
              allowDeselect={false}
              value={guild.id}
              data={guilds.map(({ id, name }) => ({ value: id, label: name }))}
              onChange={setSelected}
            />
            {channels.isPending && <Loader aria-label='Loading Discord channels' />}
            {channels.error && <Alert color='red'>{httpErrorToHuman(channels.error)}</Alert>}
            {channels.data && (
              <ChannelForm
                key={guild.id}
                guild={guild}
                initial={channels.data.channels}
                available={channels.data.available}
              />
            )}
          </>
        )}
      </Stack>
    </AdminContentContainer>
  );
}

import {
  Accordion,
  Alert,
  Badge,
  Button,
  Card,
  Code,
  Group,
  Loader,
  PasswordInput,
  SimpleGrid,
  Stack,
  Text,
  Textarea,
  TextInput,
  Title,
} from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import AccountContentContainer from '@/elements/containers/AccountContentContainer.tsx';
import AdminContentContainer from '@/elements/containers/AdminContentContainer.tsx';
import { safeSessionStorageSet } from '@/lib/safeStorage.ts';
import { useAuth } from '@/providers/AuthProvider.tsx';

type Ticket = { uuid: string; subject: string; user_uuid: string; closed: boolean; updated: string };
type Message = { uuid: string; body: string; staff: boolean; created: string };
type TicketAction = { action: 'reply'; body: string } | { action: 'close' | 'reopen' };
const articles = [
  {
    title: 'How do I join my server?',
    body: 'Open your server in the dashboard and copy its address from the console or Allocations. Include the assigned port when adding it to your game client.',
  },
  {
    title: 'Why did my Minecraft server stop on first start?',
    body: 'Minecraft requires EULA acceptance. Review the prompt in the server console. If you agree, use the Accept EULA action and start the server again.',
  },
  {
    title: 'How do I connect with an SSH key?',
    body: 'Create an Ed25519 key on your device and add its public key under Account → SSH Keys. Use the host, port and server-specific username shown in SSH or SFTP details. Select the private key as your identity.',
  },
  {
    title: 'Where do I manage billing or download my files?',
    body: 'Your Billing page shows purchases, renewals and cancellations. During the grace period after expiry, use the download button there to save your server files.',
  },
];

function KnowledgeBase() {
  return (
    <Stack>
      <Title order={2}>Knowledge base</Title>
      <Accordion variant='separated'>
        {articles.map((article) => (
          <Accordion.Item value={article.title} key={article.title}>
            <Accordion.Control>{article.title}</Accordion.Control>
            <Accordion.Panel>
              <Text>{article.body}</Text>
            </Accordion.Panel>
          </Accordion.Item>
        ))}
      </Accordion>
    </Stack>
  );
}

function Tickets({ admin = false }: { admin?: boolean }) {
  const [params, setParams] = useSearchParams();
  const ticketParam = params.get('ticket');
  const selected = ticketParam && /^[a-f0-9-]{36}$/i.test(ticketParam) ? ticketParam : null;
  const [subject, setSubject] = useState('');
  const [description, setDescription] = useState('');
  const [reply, setReply] = useState('');
  const client = useQueryClient();
  const api = admin ? '/api/admin/support' : '/api/client/support';
  const key = ['support', admin];
  const select = (id?: string) => {
    setReply('');
    setParams(id ? { ticket: id } : {});
  };
  const list = useQuery({
    queryKey: key,
    queryFn: async () => (await axiosInstance.get<{ tickets: Ticket[] }>(api)).data.tickets,
  });
  const detail = useQuery({
    queryKey: [...key, selected],
    queryFn: async () => (await axiosInstance.get<{ ticket: Ticket; messages: Message[] }>(`${api}/${selected}`)).data,
    enabled: !!selected,
    refetchInterval: 30_000,
  });
  const create = useMutation({
    mutationFn: async () => (await axiosInstance.post<{ uuid: string }>(api, { subject, body: description })).data.uuid,
    onSuccess: async (id) => {
      setSubject('');
      setDescription('');
      select(id);
      await client.invalidateQueries({ queryKey: key });
    },
  });
  const update = useMutation({
    mutationFn: (action: TicketAction) => axiosInstance.post(`${api}/${selected}`, action),
    onSuccess: async () => {
      setReply('');
      await client.invalidateQueries({ queryKey: key });
    },
  });
  const error = list.error ?? detail.error ?? create.error ?? update.error;
  return (
    <Stack>
      {!admin && <Title order={2}>Support tickets</Title>}
      {error && <Alert color='red'>{httpErrorToHuman(error)}</Alert>}
      {selected ? (
        <Stack>
          <Button className='self-start' variant='subtle' onClick={() => select()}>
            Back to tickets
          </Button>
          {detail.isPending && <Loader aria-label='Loading ticket' />}
          {detail.data && (
            <>
              <Group>
                <Title order={3}>{detail.data.ticket.subject}</Title>
                <Badge color={detail.data.ticket.closed ? 'gray' : 'teal'}>
                  {detail.data.ticket.closed ? 'Closed' : 'Open'}
                </Badge>
                {admin && (
                  <Text size='sm' c='dimmed'>
                    Account {detail.data.ticket.user_uuid}
                  </Text>
                )}
              </Group>
              {detail.data.messages.map((message) => (
                <Card key={message.uuid} withBorder>
                  <Group justify='space-between'>
                    <Text fw={600}>{message.staff ? 'Support staff' : admin ? 'Customer' : 'You'}</Text>
                    <Text size='sm' c='dimmed'>
                      {new Date(message.created).toLocaleString()}
                    </Text>
                  </Group>
                  <Text mt='xs' style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
                    {message.body}
                  </Text>
                </Card>
              ))}
              {(!detail.data.ticket.closed || admin) && (
                <form
                  onSubmit={(event) => {
                    event.preventDefault();
                    update.mutate({ action: 'reply', body: reply });
                  }}
                >
                  <Stack>
                    {!detail.data.ticket.closed && (
                      <Textarea
                        label='Reply'
                        value={reply}
                        maxLength={4000}
                        minRows={3}
                        onChange={(event) => setReply(event.currentTarget.value)}
                      />
                    )}
                    <Group>
                      {!detail.data.ticket.closed && (
                        <Button type='submit' disabled={!reply.trim()} loading={update.isPending}>
                          Send reply
                        </Button>
                      )}
                      <Button
                        type='button'
                        variant='light'
                        disabled={update.isPending}
                        onClick={() => update.mutate({ action: detail.data.ticket.closed ? 'reopen' : 'close' })}
                      >
                        {detail.data.ticket.closed ? 'Reopen ticket' : 'Close ticket'}
                      </Button>
                    </Group>
                  </Stack>
                </form>
              )}
            </>
          )}
        </Stack>
      ) : (
        <SimpleGrid cols={{ base: 1, md: admin ? 1 : 2 }}>
          {!admin && (
            <Card withBorder>
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  create.mutate();
                }}
              >
                <Stack>
                  <Title order={3}>Open a ticket</Title>
                  <TextInput
                    label='Subject'
                    minLength={3}
                    maxLength={120}
                    required
                    value={subject}
                    onChange={(event) => setSubject(event.currentTarget.value)}
                  />
                  <Textarea
                    label='What can we help with?'
                    maxLength={4000}
                    minRows={4}
                    required
                    value={description}
                    onChange={(event) => setDescription(event.currentTarget.value)}
                  />
                  <Button type='submit' className='self-start' loading={create.isPending}>
                    Create ticket
                  </Button>
                </Stack>
              </form>
            </Card>
          )}
          <Stack>
            {list.isPending && <Loader aria-label='Loading tickets' />}
            {list.data?.length === 0 && <Text c='dimmed'>No support tickets yet.</Text>}
            {list.data?.map((ticket) => (
              <Card withBorder key={ticket.uuid}>
                <Group justify='space-between' wrap='nowrap'>
                  <Stack gap={3}>
                    <Text fw={600} lineClamp={2}>
                      {ticket.subject}
                    </Text>
                    <Badge variant='light' color={ticket.closed ? 'gray' : 'teal'}>
                      {ticket.closed ? 'Closed' : 'Open'}
                    </Badge>
                  </Stack>
                  <Button variant='light' onClick={() => select(ticket.uuid)}>
                    View
                  </Button>
                </Group>
              </Card>
            ))}
          </Stack>
        </SimpleGrid>
      )}
    </Stack>
  );
}

function DiscordLink() {
  const queryClient = useQueryClient();
  const key = ['discord-link'];
  const [code, setCode] = useState('');
  const [apiKey, setApiKey] = useState('');
  const link = useQuery({
    queryKey: key,
    queryFn: async () =>
      (await axiosInstance.get<{ linked: boolean; configured: boolean }>('/api/client/discord')).data,
  });
  const update = useMutation({
    mutationFn: (unlink: boolean) =>
      unlink
        ? axiosInstance.delete('/api/client/discord')
        : axiosInstance.post('/api/client/discord', { code: code.trim(), api_key: apiKey.trim() }),
    onSuccess: async () => {
      setCode('');
      setApiKey('');
      await queryClient.invalidateQueries({ queryKey: key });
    },
  });
  const error = link.error ?? update.error;
  return (
    <Card withBorder id='discord'>
      <Stack>
        <Title order={2}>Discord</Title>
        {link.isPending && <Loader aria-label='Loading Discord setup' />}
        {error && <Alert color='red'>{httpErrorToHuman(error)}</Alert>}
        {link.data?.linked && (
          <Group>
            <Badge color='teal'>Linked</Badge>
            <Button variant='light' onClick={() => update.mutate(true)} loading={update.isPending}>
              Disconnect Discord
            </Button>
          </Group>
        )}
        {link.data?.configured && !link.data.linked && (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              update.mutate(false);
            }}
          >
            <Stack>
              <Text>
                Run <Code>/outback link</Code> in Discord and enter the one-time code here. Create a dedicated{' '}
                <Link to='/account/api-keys'>panel API key</Link> with the server permissions you want to use.
              </Text>
              <SimpleGrid cols={{ base: 1, sm: 2 }}>
                <TextInput
                  label='Discord linking code'
                  required
                  value={code}
                  onChange={(event) => setCode(event.currentTarget.value)}
                />
                <PasswordInput
                  label='Panel API key'
                  autoComplete='off'
                  required
                  value={apiKey}
                  onChange={(event) => setApiKey(event.currentTarget.value)}
                />
              </SimpleGrid>
              <Button type='submit' className='self-start' loading={update.isPending}>
                Link Discord
              </Button>
            </Stack>
          </form>
        )}
        {link.data && !link.data.configured && <Text c='dimmed'>The Discord bot is awaiting administrator setup.</Text>}
        {link.data?.configured && (
          <Text c='dimmed' size='sm'>
            Use <Code>/outback servers</Code> to find an ID. The bot can start, stop and restart servers, show recent
            console output, and send game commands according to your key’s permissions.
          </Text>
        )}
      </Stack>
    </Card>
  );
}

export default function Support() {
  const { user } = useAuth();
  return (
    <AccountContentContainer title='Support' subtitle='Find answers or get help with your hosting'>
      <Stack gap='xl'>
        <KnowledgeBase />
        {user ? (
          <>
            <Tickets />
            <DiscordLink />
          </>
        ) : (
          <Button
            component={Link}
            to='/auth/login'
            onClick={() => safeSessionStorageSet('post-login-redirect', '/support')}
            className='self-start'
          >
            Log in to open a ticket
          </Button>
        )}
      </Stack>
    </AccountContentContainer>
  );
}

export function AdminSupport() {
  return (
    <AdminContentContainer title='Support tickets'>
      <Tickets admin />
    </AdminContentContainer>
  );
}

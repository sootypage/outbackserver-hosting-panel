import {
  Alert,
  Button,
  Card,
  Code,
  CopyButton,
  Group,
  Modal,
  PasswordInput,
  Select,
  Stack,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import { useServerCan } from '@/plugins/usePermissions.ts';

type Link = { uuid: string; label: string; database_uuid: string | null };
type List = { links: Link[]; available: [id: string, database: string, server: string][] };
type Details =
  | { kind: 'external'; url: string }
  | { kind: 'managed'; database: { host: string; port: number; name: string; username: string; password: string } };

function Field({ label, value }: { label: string; value: string }) {
  return (
    <Group justify='space-between' wrap='wrap'>
      <Text size='sm'>{label}</Text>
      <Code style={{ overflowWrap: 'anywhere', whiteSpace: 'normal' }}>{value}</Code>
      <CopyButton value={value}>
        {({ copied, copy }) => (
          <Button size='compact-xs' variant='light' onClick={copy}>
            {copied ? 'Copied' : 'Copy'}
          </Button>
        )}
      </CopyButton>
    </Group>
  );
}

export default function DatabaseLinks({ server }: { server: string }) {
  const path = `/api/client/servers/${server}/databases/links`;
  const queryKey = ['database-links', server];
  const queryClient = useQueryClient();
  const canCreate = useServerCan('databases.create');
  const canDelete = useServerCan('databases.delete');
  const canReveal = useServerCan('databases.read-password');
  const [kind, setKind] = useState<'managed' | 'external' | null>(null);
  const [database, setDatabase] = useState<string | null>(null);
  const [label, setLabel] = useState('');
  const [url, setUrl] = useState('');
  const [revealing, setRevealing] = useState<Link | null>(null);
  const [removing, setRemoving] = useState<Link | null>(null);
  const query = useQuery({
    queryKey,
    queryFn: async () => (await axiosInstance.get<List>(path)).data,
  });
  const attachment = useMutation({
    mutationFn: () => axiosInstance.post(path, kind === 'external' ? { kind, label, url } : { kind, database }),
    onSuccess: async () => {
      setKind(null);
      setDatabase(null);
      setLabel('');
      setUrl('');
      await queryClient.invalidateQueries({ queryKey });
    },
  });
  const details = useMutation({
    mutationFn: async (uuid: string) => (await axiosInstance.get<Details>(`${path}/${uuid}`)).data,
  });
  const detach = useMutation({
    mutationFn: (uuid: string) => axiosInstance.delete(`${path}/${uuid}`),
    onSuccess: async () => {
      setRemoving(null);
      await queryClient.invalidateQueries({ queryKey });
    },
  });
  return (
    <Card withBorder mt='md'>
      <Stack>
        <Title order={2}>Linked databases</Title>
        <Text size='sm' c='dimmed'>
          Use a database from another server you own or save a connection URL for a database you run.
        </Text>
        {canCreate && (
          <Group>
            <Button
              variant='light'
              onClick={() => {
                attachment.reset();
                setKind('managed');
              }}
            >
              Link an existing database
            </Button>
            <Button
              variant='light'
              onClick={() => {
                attachment.reset();
                setKind('external');
              }}
            >
              Add external database
            </Button>
          </Group>
        )}
        {query.error && <Alert color='red'>{httpErrorToHuman(query.error)}</Alert>}
        {query.data?.links?.length === 0 && (
          <Text size='sm' c='dimmed'>
            No database links yet.
          </Text>
        )}
        {query.data?.links?.map((item) => (
          <Group key={item.uuid} justify='space-between'>
            <Text>
              {item.label} · {item.database_uuid ? 'Shared' : 'External'}
            </Text>
            <Group gap='xs'>
              {canReveal && (
                <Button
                  variant='light'
                  onClick={() => {
                    details.reset();
                    setRevealing(item);
                    details.mutate(item.uuid);
                  }}
                >
                  Connection details
                </Button>
              )}
              {canDelete && (
                <Button
                  variant='subtle'
                  color='red'
                  onClick={() => {
                    detach.reset();
                    setRemoving(item);
                  }}
                >
                  Unlink
                </Button>
              )}
            </Group>
          </Group>
        ))}
      </Stack>
      <Modal
        opened={kind !== null}
        onClose={() => {
          setKind(null);
          setDatabase(null);
          setLabel('');
          setUrl('');
        }}
        title={kind === 'managed' ? 'Link an existing database' : 'Add external database'}
      >
        <form
          onSubmit={(event) => {
            event.preventDefault();
            attachment.mutate();
          }}
        >
          <Stack>
            {kind === 'managed' ? (
              <Select
                label='Database from another server'
                searchable
                data={(query.data?.available ?? []).map(([id, name, owner]) => ({
                  value: id,
                  label: `${name} · ${owner}`,
                }))}
                nothingFoundMessage='No other owned databases available'
                value={database}
                onChange={setDatabase}
              />
            ) : (
              <>
                <TextInput
                  label='Connection label'
                  value={label}
                  maxLength={100}
                  required
                  onChange={(event) => setLabel(event.currentTarget.value)}
                />
                <PasswordInput
                  label='Database connection URL'
                  value={url}
                  maxLength={4096}
                  required
                  autoComplete='off'
                  placeholder='postgresql://user:password@db.example.com:5432/app'
                  onChange={(event) => setUrl(event.currentTarget.value)}
                />
                <Text size='sm' c='dimmed'>
                  Use the saved URL in your application. The database must be reachable from the server.
                </Text>
              </>
            )}
            {attachment.error && <Alert color='red'>{httpErrorToHuman(attachment.error)}</Alert>}
            <Button
              type='submit'
              disabled={kind === 'managed' ? !database : !label.trim() || !url.trim()}
              loading={attachment.isPending}
            >
              Save link
            </Button>
          </Stack>
        </form>
      </Modal>
      <Modal
        opened={!!revealing}
        onClose={() => {
          details.reset();
          setRevealing(null);
        }}
        title={revealing?.label ?? 'Database connection'}
      >
        <Stack>
          {details.isPending && <Text>Loading connection details…</Text>}
          {details.error && <Alert color='red'>{httpErrorToHuman(details.error)}</Alert>}
          {details.data?.kind === 'external' && <Field label='Connection URL' value={details.data.url} />}
          {details.data?.kind === 'managed' && (
            <>
              <Field label='Host' value={details.data.database.host} />
              <Field label='Port' value={String(details.data.database.port)} />
              <Field label='Database name' value={details.data.database.name} />
              <Field label='Username' value={details.data.database.username} />
              <Field label='Password' value={details.data.database.password} />
            </>
          )}
        </Stack>
      </Modal>
      <Modal opened={!!removing} onClose={() => setRemoving(null)} title='Unlink database'>
        <Stack>
          <Text>Remove {removing?.label} from this server’s saved connections?</Text>
          {detach.error && <Alert color='red'>{httpErrorToHuman(detach.error)}</Alert>}
          <Button color='red' loading={detach.isPending} onClick={() => removing && detach.mutate(removing.uuid)}>
            Unlink
          </Button>
        </Stack>
      </Modal>
    </Card>
  );
}

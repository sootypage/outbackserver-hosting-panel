import type { UseFormReturnType } from '@mantine/form';
import type { z } from 'zod';
import { useState } from 'react';
import type { adminEggUpdateSchema } from '@/lib/schemas/admin/eggs.ts';
import Select from '@/elements/input/Select.tsx';
import TextArea from '@/elements/input/TextArea.tsx';
import TextInput from '@/elements/input/TextInput.tsx';
import Group from '@/elements/layout/Group.tsx';
import Stack from '@/elements/layout/Stack.tsx';

const templates = {
  custom: { image: '', startup: '', ready: '', stop: '' },
  java: {
    image: 'ghcr.io/pterodactyl/yolks:java_21',
    startup: 'java -jar server.jar nogui',
    ready: 'Done (',
    stop: 'stop',
  },
  node: {
    image: 'ghcr.io/ptero-eggs/yolks:nodejs_22',
    startup: 'if [ -f package.json ]; then npm install --omit=dev || exit 1; fi; exec node index.js',
    ready: '',
    stop: '',
  },
  python: { image: 'ghcr.io/ptero-eggs/yolks:python_3.12', startup: 'python -u bot.py', ready: '', stop: '' },
  website: {
    image: 'ghcr.io/ptero-eggs/yolks:python_3.12',
    startup: 'mkdir -p public && exec python -u -m http.server {{SERVER_PORT}} --bind 0.0.0.0 --directory public',
    ready: 'Serving HTTP on',
    stop: '',
  },
} as const;

export default function GuidedEggFields({
  form,
  installer,
  setInstaller,
}: {
  form: UseFormReturnType<z.infer<typeof adminEggUpdateSchema>>;
  installer: string;
  setInstaller: (value: string) => void;
}) {
  const [fields, setFields] = useState(() => {
    const values = form.getValues();
    return {
      image: Object.values(values.dockerImages)[0] ?? '',
      startup: Object.values(values.startupCommands)[0] ?? '',
      ready: values.configStartup.done[0] ?? '',
      stop: values.configStop.type === 'command' ? (values.configStop.value ?? '') : '',
    };
  });

  function applyTemplate(value: keyof typeof templates) {
    const template = templates[value];
    setFields(template);
    form.setValues({
      dockerImages: { Default: template.image },
      startupCommands: { Default: template.startup },
      configStartup: { done: template.ready ? [template.ready] : [], stripAnsi: false },
      configStop: template.stop ? { type: 'command', value: template.stop } : { type: 'docker', value: null },
    });
  }

  return (
    <Stack>
      <Select
        label='Starter template'
        placeholder='Select a starting point'
        data={[
          { value: 'custom', label: 'Custom game or service' },
          { value: 'java', label: 'Java game server' },
          { value: 'node', label: 'Node.js bot or service' },
          { value: 'python', label: 'Python bot or service' },
          { value: 'website', label: 'Static website' },
        ]}
        onChange={(value) => {
          if (value && Object.hasOwn(templates, value)) applyTemplate(value as keyof typeof templates);
        }}
      />
      <TextInput
        label='Docker image'
        description='Use a Wings-compatible image with the tools your application needs.'
        placeholder='registry.example.com/game:version'
        required
        value={fields.image}
        onChange={(event) => {
          const image = event.currentTarget.value;
          setFields({ ...fields, image });
          form.setFieldValue('dockerImages', { Default: image });
        }}
      />
      <TextInput
        label='Startup command'
        description='The command Wings runs inside the container. Use {{SERVER_PORT}} for the assigned port.'
        required
        value={fields.startup}
        onChange={(event) => {
          const startup = event.currentTarget.value;
          setFields({ ...fields, startup });
          form.setFieldValue('startupCommands', { Default: startup });
        }}
      />
      <Group grow>
        <TextInput
          label='Ready log text'
          description='Optional text the program prints when it finishes starting.'
          value={fields.ready}
          onChange={(event) => {
            const value = event.currentTarget.value;
            setFields({ ...fields, ready: value });
            form.setFieldValue('configStartup.done', value ? [value] : []);
          }}
        />
        <TextInput
          label='Stop command'
          description='Leave blank to let Docker stop the container.'
          value={fields.stop}
          onChange={(event) => {
            const value = event.currentTarget.value;
            setFields({ ...fields, stop: value });
            form.setFieldValue('configStop', value ? { type: 'command', value } : { type: 'docker', value: null });
          }}
        />
      </Group>
      <TextArea
        label='Optional installation script'
        description='Runs in a Debian installer container. Put server files in /mnt/server. Leave blank for files users upload themselves.'
        rows={5}
        value={installer}
        onChange={(event) => setInstaller(event.currentTarget.value)}
      />
    </Stack>
  );
}

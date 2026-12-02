import { Badge, Button, Card, Group, SimpleGrid, Stack, Text, Title } from '@mantine/core';
import { IconBrandDiscord, IconDeviceGamepad2, IconWorldWww } from '@tabler/icons-react';
import { useQuery } from '@tanstack/react-query';
import { useEffect } from 'react';
import { Link, useLocation } from 'react-router';
import { axiosInstance } from '@/api/axios.ts';
import { money, type Category } from '@/api/shop.ts';
import AccountContentContainer from '@/elements/containers/AccountContentContainer.tsx';
import { useAuth } from '@/providers/AuthProvider.tsx';
import { useGlobalStore } from '@/stores/global.ts';

type Product = { id: string; name: string; category: Category; starting_price: number; free: boolean };
const offers = [
  {
    name: 'Game servers',
    icon: IconDeviceGamepad2,
    categories: ['minecraft', 'game'],
    description: 'Host Minecraft and other multiplayer games in your chosen region.',
  },
  {
    name: 'Discord bots',
    icon: IconBrandDiscord,
    categories: ['discord_bot'],
    description: 'Run your Discord bot with its own files, console and resources.',
  },
  {
    name: 'Websites',
    icon: IconWorldWww,
    categories: ['website'],
    description: 'Publish a website or app and link your own domain.',
  },
];

export default function PublicHome() {
  const { user } = useAuth();
  const { hash } = useLocation();
  const settings = useGlobalStore((state) => state.settings.app);
  const products = useQuery({
    queryKey: ['public-catalog'],
    queryFn: async () => (await axiosInstance.get<{ products: Product[] }>('/api/public/catalog')).data.products,
  });
  useEffect(() => {
    if (hash === '#plans') document.getElementById('plans')?.scrollIntoView({ behavior: 'smooth' });
  }, [hash]);

  return (
    <AccountContentContainer title={settings.name} subtitle='Game server, Discord bot and website hosting'>
      <Stack gap='lg'>
        <Group>
          <Button component={Link} to={user ? '/shop' : '/#plans'}>
            Explore hosting
          </Button>
          <Button component={Link} to='/status' variant='light'>
            Service status
          </Button>
          <Button component={Link} to='/support' variant='subtle'>
            Get support
          </Button>
        </Group>
        <Stack id='plans'>
          <Title order={2}>Hosting plans</Title>
          <SimpleGrid cols={{ base: 1, sm: 2, xl: 3 }}>
            {offers.map(({ name, icon: Icon, categories, description }) => {
              const plans = products.data?.filter((item) => !item.free && categories.includes(item.category)) ?? [];
              const starting = plans.length ? Math.min(...plans.map((plan) => plan.starting_price)) : null;
              return (
                <Card withBorder key={name}>
                  <Stack align='start' h='100%'>
                    <Icon size={26} />
                    <Title order={3}>{name}</Title>
                    <Text c='dimmed'>{description}</Text>
                    {starting !== null && <Text mt='auto'>From {money(starting)} per 30 days</Text>}
                    {plans.length > 0 && (
                      <Group>
                        {plans.map((plan) => (
                          <Button
                            key={plan.id}
                            component={Link}
                            to={`/shop/${plan.id}`}
                            variant='light'
                            size='compact-md'
                          >
                            {plan.name}
                          </Button>
                        ))}
                      </Group>
                    )}
                  </Stack>
                </Card>
              );
            })}
          </SimpleGrid>
        </Stack>
        {products.data?.some((product) => product.free) && (
          <Card withBorder>
            <Group justify='space-between'>
              <Stack gap='xs'>
                <Badge color='teal'>Free Servers</Badge>
                <Text>Host one free server per account.</Text>
              </Stack>
              <Button component={Link} to='/shop/free' variant='light'>
                View free plans
              </Button>
            </Group>
          </Card>
        )}
      </Stack>
    </AccountContentContainer>
  );
}

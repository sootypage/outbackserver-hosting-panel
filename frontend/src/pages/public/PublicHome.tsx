import { Button } from '@mantine/core';
import { IconArrowRight, IconBrandDiscord, IconDeviceGamepad2, IconWorldWww } from '@tabler/icons-react';
import { useQuery } from '@tanstack/react-query';
import { useEffect } from 'react';
import { Link, useLocation } from 'react-router';
import { axiosInstance } from '@/api/axios.ts';
import { money, type Category } from '@/api/shop.ts';
import { useAuth } from '@/providers/AuthProvider.tsx';
import { useGlobalStore } from '@/stores/global.ts';
import { useRelativePageStore } from '@/stores/relativePage.ts';

type Product = {
  id: string;
  name: string;
  description: string;
  category: Category;
  starting_price: number;
  free: boolean;
};
const offers = [
  {
    name: 'Game servers',
    icon: IconDeviceGamepad2,
    categories: ['minecraft', 'game'],
    description: 'Host a Minecraft world with friends or run a server for your whole community.',
  },
  {
    name: 'Discord bots',
    icon: IconBrandDiscord,
    categories: ['discord_bot'],
    description: 'Run your Discord bot on a dedicated plan with its own files, console and resource limits.',
  },
  {
    name: 'Websites',
    icon: IconWorldWww,
    categories: ['website'],
    description: 'Host a website or small app and connect a domain you already own.',
  },
];

export default function PublicHome() {
  const { user } = useAuth();
  const { hash } = useLocation();
  const settings = useGlobalStore((state) => state.settings.app);
  const setTitle = useRelativePageStore((state) => state.setTitle);
  const products = useQuery({
    queryKey: ['public-catalog'],
    queryFn: async () => (await axiosInstance.get<{ products: Product[] }>('/api/public/catalog')).data.products,
  });
  useEffect(() => {
    setTitle(settings.name);
  }, [setTitle, settings.name]);
  useEffect(() => {
    if (hash === '#plans') document.getElementById('plans')?.scrollIntoView({ behavior: 'smooth' });
  }, [hash]);

  return (
    <>
      <section className='public-hero' aria-labelledby='hero-heading'>
        <div className='public-shell public-hero-inner'>
          <h1 id='hero-heading'>
            Your next server
            <br className='public-break' /> starts here.
          </h1>
          <p>Host your game servers, Discord bots and websites with OutbackServer Hosting.</p>
          <div className='public-hero-actions'>
            <Button
              component={Link}
              to={user ? '/shop' : '/#plans'}
              color='orange'
              size='md'
              rightSection={<IconArrowRight size={18} />}
            >
              Explore hosting
            </Button>
            <Link className='public-secondary' to='/status'>
              View service status
            </Link>
          </div>
        </div>
      </section>
      <section id='plans' className='public-shell public-section'>
        <h2>What we host</h2>
        <div className='public-offers'>
          {offers.map(({ name, icon: Icon, categories, description }) => {
            const plans = products.data?.filter((item) => !item.free && categories.includes(item.category)) ?? [];
            const starting = plans.length ? Math.min(...plans.map((plan) => plan.starting_price)) : null;
            return (
              <article className='public-card public-offer' key={name}>
                <span className='public-card-icon'>
                  <Icon size={24} stroke={1.7} />
                </span>
                <h3>{name}</h3>
                <p>{description}</p>
                {starting !== null && (
                  <div className='public-price'>
                    From <strong>{money(starting)}</strong> / 30 days
                  </div>
                )}
                {plans.length > 0 && (
                  <div className='public-offer-links'>
                    {plans.map((plan) => (
                      <Link to={`/shop/${plan.id}`} key={plan.id}>
                        {plan.name}
                        <IconArrowRight size={15} />
                      </Link>
                    ))}
                  </div>
                )}
              </article>
            );
          })}
        </div>
        {products.data?.some((product) => product.free) && (
          <div className='public-notice'>
            <div>
              <h3>Free Servers</h3>
              <p>Host one free server per account.</p>
            </div>
            <Button component={Link} to='/shop/free' color='orange' rightSection={<IconArrowRight size={18} />}>
              View free plans
            </Button>
          </div>
        )}
        {!user && settings.registrationEnabled && (
          <div className='public-notice'>
            <div>
              <h3>Ready to get started?</h3>
              <p>Create an account to choose a plan and server region.</p>
            </div>
            <Button
              component={Link}
              to={settings.passwordLoginEnabled ? '/auth/register' : '/auth/login/oauth'}
              color='orange'
            >
              Create an account
            </Button>
          </div>
        )}
      </section>
    </>
  );
}

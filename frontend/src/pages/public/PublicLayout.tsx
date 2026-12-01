import { Button } from '@mantine/core';
import { Link, NavLink, Outlet, useLocation } from 'react-router';
import { useAuth } from '@/providers/AuthProvider.tsx';
import { useGlobalStore } from '@/stores/global.ts';
import './public.css';

export default function PublicLayout() {
  const { user } = useAuth();
  const { pathname } = useLocation();
  const settings = useGlobalStore((state) => state.settings.app);
  return (
    <div className='public-site'>
      <header className='public-header'>
        <div className='public-shell public-nav'>
          <Link to='/' className='public-brand'>
            <img src='/icon.svg' width={38} height={38} alt='' />
            {settings.name}
          </Link>
          <nav aria-label='Main navigation'>
            <NavLink to='/' end>
              Home
            </NavLink>
            <Link to={user ? '/shop' : '/#plans'}>Hosting</Link>
            <NavLink to='/status'>Status</NavLink>
          </nav>
          <div className='public-actions'>
            {user ? (
              <Button component={Link} to='/dashboard' size='sm' color='orange' variant='light'>
                Dashboard
              </Button>
            ) : (
              <>
                <Link className='public-login' to='/auth/login'>
                  Log in
                </Link>
                {settings.registrationEnabled && (
                  <Button
                    component={Link}
                    to={settings.passwordLoginEnabled ? '/auth/register' : '/auth/login/oauth'}
                    size='sm'
                    color='orange'
                  >
                    Sign up
                  </Button>
                )}
              </>
            )}
          </div>
        </div>
      </header>
      <main>
        <Outlet />
      </main>
      <footer className='public-footer'>
        <div className='public-shell'>
          <Link to='/'>{settings.name}</Link>
          <div>
            {pathname !== '/status' && <Link to='/status'>Service status</Link>}
            <Link to={user ? '/dashboard' : '/auth/login'}>{user ? 'Dashboard' : 'Log in'}</Link>
          </div>
        </div>
      </footer>
    </div>
  );
}

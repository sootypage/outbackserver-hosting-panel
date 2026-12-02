import {
  faCircleQuestion,
  faHeartbeat,
  faHouse,
  faRightToBracket,
  faUserPlus,
} from '@fortawesome/free-solid-svg-icons';
import { Link, Outlet } from 'react-router';
import AppIcon from '@/elements/AppIcon.tsx';
import Container from '@/elements/layout/Container.tsx';
import Sidebar from '@/elements/navigation/Sidebar.tsx';
import { useGlobalStore } from '@/stores/global.ts';

export default function PublicLayout({ isNormal }: { isNormal: boolean }) {
  const settings = useGlobalStore((state) => state.settings.app);

  return (
    <div className='lg:flex h-full'>
      {isNormal && (
        <Sidebar
          header={
            <Link to='/' className='w-full'>
              <AppIcon />
            </Link>
          }
        >
          <Sidebar.Link to='/' end icon={faHouse} name='Home' />
          <Sidebar.Link to='/status' icon={faHeartbeat} name='Status' />
          <Sidebar.Link to='/support' icon={faCircleQuestion} name='Support' />
          <Sidebar.Divider />
          <Sidebar.Link to='/auth/login' icon={faRightToBracket} name='Log in' />
          {settings.registrationEnabled && (
            <Sidebar.Link
              to={settings.passwordLoginEnabled ? '/auth/register' : '/auth/login/oauth'}
              icon={faUserPlus}
              name='Sign up'
            />
          )}
        </Sidebar>
      )}
      <div className='min-w-0 flex-1'>
        <Container isNormal={isNormal}>
          <Outlet />
        </Container>
      </div>
    </div>
  );
}

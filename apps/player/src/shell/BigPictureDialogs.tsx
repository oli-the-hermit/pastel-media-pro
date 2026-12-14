import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, IconFullscreen, IconFullscreenExit, IconLogOut, Modal, ModalForm } from '@pastel-studio/react';
import { closeWindow } from '@pastel-studio/desktop';
import { getSettings } from '../settings';
import { strings } from '../strings';
import { enterBigPicture, isBigPicture, leaveBigPicture, onBigPictureFailed, onBlockedInBigPicture } from './bigPicture';

/** The window's toasts (`App` holds them, so they come as an argument and not from its context). */
type Notify = (message: string, tone: 'info' | 'error') => void;

/** The offer is made once each time the app runs. */
let offered = false;

/** For tests: the offer may be made again. */
export function resetBigPictureOffer(): void {
  offered = false;
}

export interface BigPictureDialogs {
  /**
   * Back on a page with nothing to go back to. In Big Picture that opens the menu to leave it or to close the app,
   * and says `true`; in the normal window it does nothing.
   */
  rootBack: () => boolean;
  /**
   * A controller did something. The first time in the normal window the offer to open Big Picture shows instead
   * (`true`: what the controller asked for is not done).
   */
  padWoke: () => boolean;
  /** The two dialogs, for the shell's overlays. */
  dialogs: React.ReactNode;
}

/**
 * Leaving Big Picture and being offered it: the menu behind Back on a first page (Leave Big Picture, Close the
 * app), and the question when a controller wakes in the normal window. Also tells why something that opens
 * another window was not done.
 */
export function useBigPictureDialogs(notify: Notify): BigPictureDialogs {
  const [menu, setMenu] = useState(false);
  const [offer, setOffer] = useState(false);
  const leaveButton = useRef<HTMLButtonElement>(null);
  const yesButton = useRef<HTMLButtonElement>(null);

  useEffect(() => onBlockedInBigPicture(() => notify(strings.bigPicture.notHere, 'info')), [notify]);
  useEffect(() => onBigPictureFailed((reason) => notify(strings.bigPicture.failed(reason), 'error')), [notify]);

  const rootBack = useCallback(() => {
    if (!isBigPicture()) return false;
    setMenu(true);
    return true;
  }, []);

  const padWoke = useCallback(() => {
    if (offered || isBigPicture() || !getSettings().offerBigPicture) return false;
    offered = true;
    setOffer(true);
    return true;
  }, []);

  const b = strings.bigPicture;
  const dialogs = (
    <>
      {/* Both stay a column of large buttons, for a remote: the one exception to the buttons at a dialog's end (ux.md §6). */}
      <Modal isOpen={menu} title={b.menuTitle} onClose={() => setMenu(false)} dismissible initialFocus={leaveButton}>
        <ModalForm as="div">
          <Button
            ref={leaveButton}
            size="lg"
            block
            icon={<IconFullscreenExit size={18} />}
            onClick={() => {
              setMenu(false);
              void leaveBigPicture();
            }}
          >
            {b.leave}
          </Button>
          <Button size="lg" block icon={<IconLogOut size={18} />} onClick={() => void closeWindow().catch(() => {})}>
            {b.close}
          </Button>
        </ModalForm>
      </Modal>
      <Modal isOpen={offer} title={b.offerTitle} description={b.offer} onClose={() => setOffer(false)} dismissible initialFocus={yesButton}>
        <ModalForm as="div">
          <Button
            ref={yesButton}
            variant="primary"
            size="lg"
            block
            icon={<IconFullscreen size={18} />}
            onClick={() => {
              setOffer(false);
              void enterBigPicture();
            }}
          >
            {b.offerYes}
          </Button>
          <Button size="lg" block onClick={() => setOffer(false)}>
            {b.offerNo}
          </Button>
          <p className="mp-note">{b.offerHint}</p>
        </ModalForm>
      </Modal>
    </>
  );
  return { rootBack, padWoke, dialogs };
}

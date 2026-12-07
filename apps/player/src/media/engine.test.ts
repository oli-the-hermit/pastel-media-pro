import { describe, expect, it } from 'vitest';
import { hasPicture, type EngineStatus } from './engine';

const film = 'D:/Films/Heat (1995).mkv';
const status = (over: Partial<EngineStatus> = {}): EngineStatus => ({ ready: true, path: film, voReady: 'yes', frame: '0', pos: '0', ...over });

describe("a video's picture is up", () => {
  it('as soon as the engine says so, whatever the last look at it showed', () => {
    expect(hasPicture({ ready: true }, film, 40, film)).toBe(true);
    expect(hasPicture(status({ path: 'D:/Films/Ronin (1998).mkv' }), film, 40, film)).toBe(true);
    // It said so of another file (the one before): not this one's picture
    expect(hasPicture(status({ path: 'D:/Films/Ronin (1998).mkv' }), film, 40, 'D:/Films/Ronin (1998).mkv')).toBe(false);
    expect(hasPicture(status(), film, 40, '')).toBe(false);
  });

  it('or once a look at the engine shows a frame of it', () => {
    expect(hasPicture(status({ frame: '1' }), film, 300)).toBe(true);
    expect(hasPicture(status({ pos: '1500.2' }), film, 300)).toBe(true);
    expect(hasPicture(status({ voReady: 'no', frame: '3' }), film, 300)).toBe(false);
  });

  it('and is never waited for without end', () => {
    expect(hasPicture(status(), film, 2400)).toBe(false);
    expect(hasPicture(status(), film, 2600)).toBe(true);
    expect(hasPicture(status({ voReady: 'no' }), film, 5000)).toBe(false);
    expect(hasPicture(status({ voReady: 'no' }), film, 6100)).toBe(true);
  });
});

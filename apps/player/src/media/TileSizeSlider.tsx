import { useLayoutEffect } from 'react';
import { IconViewTiles, Slider } from '@pastel-studio/react';
import { updateSettings, useSettings } from '../settings';
import { useBigPicture } from '../shell/bigPicture';
import { strings } from '../strings';
import { TILE_MAX, TILE_MIN, TILE_PRESETS, TILE_STEP, applyTileWidth, tileWidthOf } from './tileSize';

/** The window's tiles are as wide as the settings say, in Big Picture too. Used once, by the app. */
export function useTileSize(): void {
  const { tileWidth } = useSettings();
  const tv = useBigPicture();
  useLayoutEffect(() => applyTileWidth(tileWidth, tv), [tileWidth, tv]);
}

/**
 * The size of the tiles: Pastel Studio Pro's control as it is there (the tiles icon and a small slider with a gap
 * at each preset, no words on screen), at the end of a page's second line of controls, before the sort (ux.md §6).
 * One size for the whole app. Not in Big Picture: a slider would hold the arrows that walk the window.
 */
export function TileSizeSlider() {
  const { tileWidth } = useSettings();
  const tv = useBigPicture();
  if (tv) return null;
  return (
    <div className="mp-size-slider">
      <IconViewTiles size={15} aria-hidden="true" />
      <Slider
        size="sm"
        label={strings.lists.tileSize}
        value={tileWidth}
        min={TILE_MIN}
        max={TILE_MAX}
        step={TILE_STEP}
        marks={TILE_PRESETS.map((value) => ({ value }))}
        valueText={strings.lists.tileSizeValue}
        onChange={(value) => updateSettings({ tileWidth: tileWidthOf(value) })}
      />
    </div>
  );
}

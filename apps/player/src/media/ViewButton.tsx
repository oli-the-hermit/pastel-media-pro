import { Button, FilterChips, IconChecklist, IconSliders, SegmentedControl } from '@pastel-studio/react';
import { useBigPicture } from '../shell/bigPicture';
import { PanelButton } from '../shell/PanelButton';
import { strings } from '../strings';
import type { Selecting } from './Selecting';
import { TileSizeSlider } from './TileSizeSlider';

export type Layout = 'rows' | 'grid';
const LAYOUTS = (['rows', 'grid'] as const).map((value) => ({ value, label: strings.streaming.layouts[value] }));

/**
 * "View": how a page's titles are shown, all in one panel (ux.md §6, 2026-12-20): as rows or a grid, their size, their
 * order, and choosing several of them. A part that a page has no use for is left out.
 */
export function ViewButton<T extends string>({ layout, sort, selecting }: {
  layout?: { value: Layout; onChange: (layout: Layout) => void };
  sort?: { orders: readonly T[]; labels: Record<T, string>; value: T; onChange: (order: T) => void };
  selecting?: Selecting;
}) {
  const tv = useBigPicture();
  return (
    <PanelButton
      label={strings.lists.view}
      className="mp-view-panel"
      button={(props) => (
        <Button icon={<IconSliders size={18} />} {...props}>
          {strings.lists.view}
        </Button>
      )}
    >
      {(close) => (
        <>
          {layout ? <SegmentedControl surface={1} className="mp-view-layout" options={LAYOUTS} value={layout.value} onChange={layout.onChange} ariaLabel={strings.streaming.layoutLabel} /> : undefined}
          {tv ? undefined : (
            <div className="mp-panel-part">
              <h3 className="mp-panel-label">{strings.lists.tileSize}</h3>
              <TileSizeSlider />
            </div>
          )}
          {sort ? (
            <div className="mp-panel-part">
              <h3 className="mp-panel-label">{strings.lists.sortBy}</h3>
              <FilterChips wrap className="mp-view-sort" options={sort.orders.map((value) => ({ value, label: sort.labels[value] }))} value={sort.value} onChange={sort.onChange} ariaLabel={strings.lists.sortBy} />
            </div>
          ) : undefined}
          {selecting ? (
            <Button
              block
              surface={3}
              icon={<IconChecklist size={18} />}
              onClick={() => {
                close();
                if (selecting.on) selecting.stop();
                else selecting.start();
              }}
            >
              {selecting.on ? strings.organise.stopSelecting : strings.organise.select}
            </Button>
          ) : undefined}
        </>
      )}
    </PanelButton>
  );
}

import { buttonClass, IconChevronDown, Menu } from '@pastel-studio/react';
import { strings } from '../strings';

/**
 * A list's sort: the order in use with a chevron on a small button, which opens a menu of the orders (Studio Pro's;
 * ux.md §6, the restyle). Not a field: among a page's controls only the search is one.
 */
export function SortMenu<T extends string>({ orders, labels, value, onChange }: {
  orders: readonly T[];
  labels: Record<T, string>;
  value: T;
  onChange: (order: T) => void;
}) {
  return (
    <Menu
      align="end"
      ariaLabel={strings.lists.sortedBy(labels[value])}
      triggerClassName={buttonClass({ size: 'sm' })}
      trigger={
        <>
          {labels[value]}
          <IconChevronDown size={14} />
        </>
      }
      items={orders.map((order) => ({ key: order, label: labels[order], checked: order === value, radio: true, onSelect: () => onChange(order) }))}
    />
  );
}

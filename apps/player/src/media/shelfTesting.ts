import { screen, within } from '@testing-library/react';
import type userEvent from '@testing-library/user-event';
import { strings } from '../strings';

type User = ReturnType<typeof userEvent.setup>;

/** For the tests of a shelf: its filter column and its View panel, as a person goes about them. */

const column = () => screen.queryByRole('complementary', { name: strings.browse.title });

/** The filter column, opened if it is not. */
export async function filters(user: User) {
  if (!column()) await user.click(screen.getByRole('button', { name: /^Filters/ }));
  return within(column()!);
}

/** One part of the filter column ("Genre", "Decade"), or null when the shelf has nothing for it. */
export async function filterPart(user: User, part: string) {
  return (await filters(user)).queryByRole('group', { name: part });
}

/** A chip of one part, by the end of its name: a resolution's has its logo first. */
export async function chip(user: User, part: string, name: string) {
  return within((await filterPart(user, part))!).getByRole('button', { name: new RegExp(`${name}$`) });
}

export const press = async (user: User, part: string, name: string) => user.click(await chip(user, part, name));

export const chipsOf = async (user: User, part: string) => within((await filterPart(user, part))!).getAllByRole('button').map((b) => b.textContent);

/** "Clear all", which shows while a filter is in use. */
export const clear = () => screen.queryByRole('button', { name: strings.browse.clear });

/** Picks rows or a grid, or an order, in the View panel, then closes it. */
export async function view(user: User, name: string) {
  await user.click(screen.getByRole('button', { name: strings.lists.view }));
  await user.click(screen.getByRole('radio', { name }));
  await user.keyboard('{Escape}');
}

/** What the View panel has in use: how titles are shown, and their order. */
export async function inView(user: User) {
  await user.click(screen.getByRole('button', { name: strings.lists.view }));
  const on = within(screen.getByRole('dialog', { name: strings.lists.view })).getAllByRole('radio', { checked: true }).map((r) => r.textContent);
  await user.keyboard('{Escape}');
  return on;
}

/** Starts choosing several titles. */
export async function selectSeveral(user: User) {
  await user.click(screen.getByRole('button', { name: strings.lists.view }));
  await user.click(screen.getByRole('button', { name: strings.organise.select }));
}

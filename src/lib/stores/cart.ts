import { writable } from 'svelte/store';
import type { Part } from '#lib/api/catalog.ts';

export interface CartLine {
  part: Part;
  quantity: number;
}

export interface Cart {
  lines: CartLine[];
  discountPercent: number;
  paymentMethod: string;
  buyerLabel: string;
}

function emptyCart(): Cart {
  return { lines: [], discountPercent: 0, paymentMethod: 'cash', buyerLabel: '' };
}

/** Panier de la vente en cours. Il survit aux changements de page jusqu'à la validation. */
export const cart = writable<Cart>(emptyCart());

export function clearCart(): void {
  cart.set(emptyCart());
}

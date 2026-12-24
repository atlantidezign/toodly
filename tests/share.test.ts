import { describe, it, expect } from 'vitest';
import { seedFromShared } from '../src/lib/share';

describe('condividi → nota', () => {
	it('unisce testo e immagini', () => {
		expect(seedFromShared({ title: ' Link ', text: 'http://a', images: ['data:image/jpeg;base64,x', 'file://no'] })).toEqual({ title: 'Link', md: 'http://a\n\n![](data:image/jpeg;base64,x)' });
	});
	it('niente da condividere: nessuna nota', () => {
		expect(seedFromShared({ text: '  ' })).toBeNull();
	});
});

import { router, usePage } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import Index from '../../pages/vendor/api-tokens/tokens/Index';
import { type MessageKey, messages } from '../../vendor/api-tokens/i18n';
import { Ui } from '../ui';

const post = vi.spyOn(router, 'post');
const remove = vi.spyOn(router, 'delete');

const token = {
    id: 7,
    name: 'Deployment',
    abilities: [
        { name: 'posts:read', label: 'Read posts' },
        { name: 'posts:write', label: 'posts.write' },
        { name: 'legacy', label: null },
    ],
    created_at: '2026-12-01T10:00:00Z',
    last_used_at: null,
    expires_at: '2027-03-01T10:00:00Z',
    expired: false,
    revoke: '/settings/api-tokens/7',
};

const props = {
    tokens: [token],
    abilities: [
        { name: 'posts:read', label: 'Read posts', preselected: true },
        { name: 'posts:write', label: 'posts.write', preselected: false },
    ],
    lifetimes: [7, 30, 90, 365],
    lifetime: 90,
    store: '/settings/api-tokens',
    revoke_all: '/settings/api-tokens',
};

describe.each(['de', 'en'])('API tokens (%s)', (locale) => {
    const t = (key: string, replace: Record<string, string | number> = {}) =>
        Object.entries(replace).reduce(
            (text, [name, value]) => text.replaceAll(`:${name}`, String(value)),
            messages[locale][`api-tokens.${key}` as MessageKey],
        );

    function renderPage(page: typeof props = props, flash: Record<string, unknown> = {}) {
        vi.mocked(usePage).mockReturnValue({
            url: '/settings/api-tokens',
            props: { locale, errors: {}, translations: { posts: { write: 'Beiträge schreiben' } } },
            flash,
        } as unknown as ReturnType<typeof usePage>);
        render(<Index {...page} />, { wrapper: Ui });

        return userEvent.setup();
    }

    it('lists the tokens with their abilities in the application’s words, and says when there are none', () => {
        renderPage();

        expect(screen.getByRole('heading', { name: t('title') })).toBeTruthy();
        expect(screen.getByText(token.name)).toBeTruthy();
        expect(screen.getByText('Read posts')).toBeTruthy();
        expect(screen.getByText('Beiträge schreiben')).toBeTruthy();
        expect(screen.getByText('legacy')).toBeTruthy();
        expect(screen.getByText(t('never_used'))).toBeTruthy();
        expect(screen.queryByText(t('expired'))).toBeNull();
    });

    it('marks an expired token', () => {
        renderPage({ ...props, tokens: [{ ...token, expired: true }] });
        expect(screen.getByText(t('expired'))).toBeTruthy();
    });

    it('says when there are no tokens and offers no revoking of all', () => {
        renderPage({ ...props, tokens: [] });

        expect(screen.getByText(t('empty'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('revoke_all') })).toBeNull();
    });

    it('makes a token with the usual abilities ticked and the lifetime chosen, after the password', async () => {
        const user = renderPage();

        await user.click(screen.getByRole('button', { name: t('new') }));
        const dialog = screen.getByRole('dialog', { name: t('create_title') });
        const create = within(dialog).getByRole('button', { name: t('create') }) as HTMLButtonElement;

        expect((within(dialog).getByLabelText('Read posts') as HTMLInputElement).checked).toBe(true);
        expect((within(dialog).getByLabelText('Beiträge schreiben') as HTMLInputElement).checked).toBe(false);
        expect((within(dialog).getByLabelText(t('days_other', { count: 90 })) as HTMLInputElement).checked).toBe(true);
        expect(create.disabled).toBe(true);

        await user.type(within(dialog).getByLabelText(t('name')), 'Laptop');
        await user.click(within(dialog).getByLabelText('Beiträge schreiben'));
        await user.click(within(dialog).getByLabelText('Read posts'));
        await user.click(within(dialog).getByLabelText(t('days_other', { count: 30 })));
        await user.type(within(dialog).getByLabelText(t('password')), 'geheim');
        await user.click(create);

        expect(post).toHaveBeenCalledWith(
            props.store,
            { name: 'Laptop', expires_in_days: 30, abilities: ['posts:write'], current_password: 'geheim' },
            expect.anything(),
        );
    });

    it('leaves out the abilities where the application declares none', async () => {
        const user = renderPage({ ...props, abilities: [] });

        await user.click(screen.getByRole('button', { name: t('new') }));
        const dialog = screen.getByRole('dialog', { name: t('create_title') });

        expect(within(dialog).queryByText(t('abilities'))).toBeNull();
    });

    it('shows a new token once, until its holder has it', async () => {
        const plain = 'lrt_8_abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJ';
        const user = renderPage(props, { api_token: { name: 'Laptop', plain_text_token: plain } });

        expect(screen.getByText(t('shown_title', { name: 'Laptop' }))).toBeTruthy();
        expect(screen.getByText(t('shown_hint'))).toBeTruthy();
        expect(screen.getByText(plain)).toBeTruthy();
        expect(screen.getByRole('button', { name: t('copy') })).toBeTruthy();

        await user.click(screen.getByRole('button', { name: t('done') }));

        expect(screen.queryByText(plain)).toBeNull();
    });

    it('copies a new token and says so, and stays as it was when the browser refuses', async () => {
        const plain = 'lrt_8_abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJ';
        const user = renderPage(props, { api_token: { name: 'Laptop', plain_text_token: plain } });
        const write = vi.spyOn(navigator.clipboard, 'writeText');

        write.mockRejectedValueOnce(new DOMException('Denied', 'NotAllowedError'));
        await user.click(screen.getByRole('button', { name: t('copy') }));
        expect(screen.getByRole('button', { name: t('copy') })).toBeTruthy();

        await user.click(screen.getByRole('button', { name: t('copy') }));
        expect(write).toHaveBeenLastCalledWith(plain);
        expect(await screen.findByRole('button', { name: t('copied') })).toBeTruthy();
    });

    it('revokes a token only once confirmed', async () => {
        const user = renderPage();

        await user.click(screen.getByRole('button', { name: t('revoke_label', { name: token.name }) }));
        const dialog = screen.getByRole('alertdialog', { name: t('revoke_title', { name: token.name }) });
        expect(remove).not.toHaveBeenCalled();

        await user.click(within(dialog).getByRole('button', { name: t('revoke') }));

        expect(remove).toHaveBeenCalledWith(token.revoke, expect.anything());
    });

    it('revokes every token only once confirmed', async () => {
        remove.mockClear();
        const user = renderPage();

        await user.click(screen.getByRole('button', { name: t('revoke_all') }));
        const dialog = screen.getByRole('alertdialog', { name: t('revoke_all_title') });
        expect(remove).not.toHaveBeenCalled();

        await user.click(within(dialog).getByRole('button', { name: t('revoke_all') }));

        expect(remove).toHaveBeenCalledWith(props.revoke_all, expect.anything());
    });
});

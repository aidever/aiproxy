"""Exercise the built Web UI against the real service and a disposable local profile."""
import json
from playwright.sync_api import sync_playwright, expect


def exercise_browser(chrome, web, destination_port, request, require):
    origin = f'http://127.0.0.1:{web}'

    def read(path):
        return json.loads(request(web, '/api/' + path))

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=chrome, headless=True)
        page = browser.new_page(locale='en-US', viewport={'width': 1100, 'height': 820})
        page.set_default_timeout(12000)
        errors = []
        page.on('pageerror', lambda error: errors.append(str(error)))
        page.route('**/*', lambda route: route.continue_() if
                   route.request.url.startswith(origin + '/') else route.abort())

        def button(name):
            return page.get_by_role('button', name=name, exact=True)

        def row(name):
            return page.get_by_text(name, exact=True).locator('..')

        try:
            page.goto(origin + '/profile')
            row('Startup profile').get_by_text('Active', exact=True).wait_for()
            page.get_by_label('Name').first.fill('Disposable fixture')
            page.locator('input[type=file]').set_input_files({
                'name': 'fixture.yaml', 'mimeType': 'text/yaml',
                'buffer': b'rules:\n  - MATCH,REJECT\n',
            })
            button('Import').click()
            for name, route in [('Disposable fixture', 'REJECT'), ('Startup profile', 'DIRECT')]:
                row(name).get_by_role('button', name='Activate', exact=True).click()
                row(name).get_by_text('Active', exact=True).wait_for()
                require(read('runtime/rules')['rules'][-1]['proxy'] == route,
                        'profile change not reflected by live Mihomo')
            print('Chromium: YAML import, profile activation and live rule changes: PASS')

            page.goto(origin + '/proxies')
            combo = page.get_by_role('combobox', name='Manual')
            for node in ('QA', 'DIRECT'):
                combo.click()
                page.get_by_role('option', name=node, exact=True).click()
                expect(combo).to_have_text(node, timeout=10000)
                require(any(g['name'] == 'Manual' and g['now'] == node
                            for g in read('runtime/selectors')['groups']), 'incorrect active selector')
            print('Chromium: live node selection and restore: PASS')

            page.goto(origin + '/rules')
            button('AI rules').click()
            page.locator('textarea:not([aria-hidden])').fill(f'Reject destination port {destination_port}')
            button('Preview changes').click()
            page.get_by_role('heading', name='Review changes', exact=True).wait_for()
            page.locator('details > summary').click()
            expect(page.locator('details pre')).to_have_text(f'+ DST-PORT,{destination_port},REJECT')
            before = read('runtime/rules')['rules']
            require(len(before) == 1 and before[0]['proxy'] == 'DIRECT', 'preview changed active rules')
            button('Apply changes (+1)').click()
            button('Undo').wait_for()
            after = read('runtime/rules')['rules']
            require(len(after) == 2 and after[0]['proxy'] == 'REJECT'
                    and after[0]['payload'] == str(destination_port), 'confirmed rule missing')
            button('Undo').click()
            page.get_by_text('Previous rules restored', exact=True).wait_for()
            restored = read('runtime/rules')['rules']
            require(len(restored) == 1 and restored[0]['proxy'] == 'DIRECT', 'undo did not restore rules')
            require(not errors, 'Web errors: ' + repr(errors[:3]))
            print('Chromium: Responses fixture, exact diff, live explicit confirmation and undo: PASS')
        except Exception:
            print('UI errors:', errors[:3])
            print('UI text:', page.locator('body').inner_text()[:700])
            raise
        finally:
            browser.close()

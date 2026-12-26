import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

export default class FeatherPanel extends Extension {
    enable() {
        this.button = new PanelMenu.Button(0, 'Restaurar Feather Music', true);
        this.button.add_child(new St.Icon({icon_name: 'audio-x-generic-symbolic', style_class: 'system-status-icon'}));
        Main.panel.addToStatusArea(this.uuid, this.button);
        this.button.hide();
        this.button.connect('button-press-event', () => {
            if (this.window)
                Main.activateWindow(this.window);
            return true;
        });
        const minimized = (_, actor) => {
            const win = actor.get_meta_window();
            if (win?.get_title() === 'Feather Music · Spotify Connect' && /brave/i.test(win.get_wm_class() ?? '')) {
                this.window = win;
                this.button.show();
            }
        };
        const clear = (_, actor) => {
            if (this.window && actor.get_meta_window() === this.window) {
                this.window = null;
                this.button.hide();
            }
        };
        this.ids = [['minimize', minimized], ['unminimize', clear], ['destroy', clear]]
            .map(([signal, handler]) => global.window_manager.connect(signal, handler));
        for (const actor of global.get_window_actors())
            if (actor.get_meta_window()?.minimized)
                minimized(null, actor);
    }
    disable() {
        for (const id of this.ids)
            global.window_manager.disconnect(id);
        this.ids = this.window = null;
        this.button.destroy();
        this.button = null;
    }
}

// Windows: Syncmax lives in the notification area. Closing the window
// hides it; the daemon keeps syncing until Quit.

import 'dart:io';

import 'package:tray_manager/tray_manager.dart';
import 'package:window_manager/window_manager.dart';

import 'controller.dart';

class DesktopTray {
  DesktopTray(this.c);

  final AppController c;
  // Kept for the app's life: a collected TrayIcon removes the icon.
  TrayIcon? _icon;
  Window? _window;
  String _tip = '';

  Future<void> init() async {
    _window = WindowManager.instance.getCurrent();
    _window?.addListener((event) {
      // The close button hides the window; Quit in the tray menu exits.
      if (event is WindowCloseRequestedEvent) {
        event.request.cancel();
        _window?.hide();
      }
    });
    final icon = TrayIcon.create();
    if (icon == null) {
      throw StateError('the system tray is not available');
    }
    icon.icon = ImageAsset.fromAsset('assets/tray.ico');
    final menu = Menu.create()!;
    menu.addItem(_item('Open Syncmax', _open));
    menu.addSeparator();
    menu.addItem(_item('Quit Syncmax (stops syncing)', _quit));
    icon.setContextMenu(menu);
    icon.setContextMenuTrigger(ContextMenuTrigger.rightClicked);
    icon.addListener((event) {
      if (event is TrayIconClickedEvent) _open();
    });
    icon.setVisible(true);
    _icon = icon;
    c.addListener(_updateTip);
    _updateTip();
  }

  MenuItem _item(String label, void Function() onClick) {
    final item = MenuItem.createWithLabelAndType(label, MenuItemType.normal)!;
    item.addListener((event) {
      if (event is MenuItemClickedEvent) onClick();
    });
    return item;
  }

  /// The tooltip says how things stand, like the window does.
  void _updateTip() {
    final states = c.folders.map(folderState).toSet();
    final tip = !c.running
        ? 'Syncmax: not syncing'
        : states.isEmpty
            ? 'Syncmax: no folders'
            : states.length == 1
                ? 'Syncmax: ${states.first}'
                : 'Syncmax: ${c.folders.length} folders';
    if (tip != _tip) {
      _tip = tip;
      _icon?.setTooltip(tip);
    }
  }

  void _open() {
    _window?.show();
    _window?.focus();
  }

  Future<void> _quit() async {
    await c.stop();
    _icon?.dispose();
    exit(0);
  }
}

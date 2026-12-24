// Windows: Syncmax lives in the notification area. Closing the window
// hides it and the daemon keeps syncing until Quit, unless Settings says
// closing quits (G4, D33).

import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:tray_manager/tray_manager.dart';
import 'package:window_manager/window_manager.dart';

import 'controller.dart';
import 'rust/api/app.dart';
import 'ui/settings_page.dart';

class DesktopTray {
  DesktopTray(this.c, this.navigator);

  final AppController c;

  /// The app's navigator, to open Settings from the tray menu.
  final GlobalKey<NavigatorState> navigator;
  // Kept for the app's life: a collected TrayIcon removes the icon.
  TrayIcon? _icon;
  MenuItem? _pauseAll;
  Window? _window;
  String _tip = '';

  Future<void> init() async {
    _window = WindowManager.instance.getCurrent();
    _window?.addListener((event) {
      // The close button hides the window, or quits if Settings says so.
      if (event is WindowCloseRequestedEvent) {
        event.request.cancel();
        if (c.settings.closeToTray) {
          _window?.hide();
        } else {
          _quit();
        }
      }
    });
    final icon = TrayIcon.create();
    if (icon == null) {
      throw StateError('the system tray is not available');
    }
    icon.icon = ImageAsset.fromAsset('assets/tray.ico');
    final menu = Menu.create()!;
    menu.addItem(_item('Open Syncmax', _open));
    final pauseAll = _item(c.pauseAllLabel, c.togglePauseAll);
    menu.addItem(pauseAll);
    _pauseAll = pauseAll;
    menu.addItem(_item('Settings', _openSettings));
    menu.addSeparator();
    menu.addItem(_item('Quit Syncmax (stops syncing)', _quit));
    icon.setContextMenu(menu);
    icon.setContextMenuTrigger(ContextMenuTrigger.rightClicked);
    icon.addListener((event) {
      if (event is TrayIconClickedEvent) _open();
    });
    icon.setVisible(true);
    // A click on a notification opens the window (G5).
    noticeClicks().listen((_) => _open());
    _icon = icon;
    c.addListener(_update);
    _update();
  }

  MenuItem _item(String label, void Function() onClick) {
    final item = MenuItem.createWithLabelAndType(label, MenuItemType.normal)!;
    item.addListener((event) {
      if (event is MenuItemClickedEvent) onClick();
    });
    return item;
  }

  /// The tooltip says how things stand, like the window does, and the
  /// Pause all item turns into Resume all once every folder is paused.
  void _update() {
    final item = _pauseAll;
    if (item != null) {
      if (item.label != c.pauseAllLabel) item.label = c.pauseAllLabel;
      final enabled = c.folders.isNotEmpty;
      if (item.isEnabled != enabled) item.isEnabled = enabled;
    }
    final states = c.folders.map(folderState).toSet();
    final tip = !c.running
        ? 'Syncmax: not syncing'
        : states.isEmpty
        ? 'Syncmax: no folders'
        : c.allPaused
        ? 'Syncmax: every folder paused'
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

  /// Show the window with Settings on top, once (not a second copy).
  void _openSettings() {
    _open();
    final nav = navigator.currentState;
    if (nav == null || !c.isSetUp) return;
    nav.popUntil((r) => r.isFirst);
    nav.push(MaterialPageRoute(builder: (_) => SettingsPage(c: c)));
  }

  Future<void> _quit() async {
    await c.stop();
    _icon?.dispose();
    exit(0);
  }
}

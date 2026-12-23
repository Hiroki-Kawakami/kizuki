self:
{ config, lib, pkgs, ... }:
let
  cfg = config.programs.kizuki;
in {
  options.programs.kizuki = {
    enable = lib.mkEnableOption "the Kizuki input method";
    user = lib.mkOption {
      type = lib.types.str;
      default = config.system.primaryUser;
      defaultText = lib.literalExpression "config.system.primaryUser";
      description = "User to install the input method for.";
    };
    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.kizuki;
      defaultText = lib.literalExpression "kizuki.packages.\${system}.kizuki";
      description = "Package providing Library/Input Methods/Kizuki.app.";
    };
  };

  config = lib.mkIf cfg.enable {
    system.activationScripts.postActivation.text = ''
      kizuki_install() {
        local src=${lib.escapeShellArg "${cfg.package}/Library/Input Methods/Kizuki.app"}
        local user=${lib.escapeShellArg cfg.user}
        local home dir dst new uid first=

        # users.users.<name>.home is unset unless the configuration declares the user.
        home=$(/usr/bin/id -P "$user" | /usr/bin/cut -d: -f9)
        if [ -z "$home" ]; then
          echo "kizuki: no home directory for user $user" >&2
          return 1
        fi
        dir="$home/Library/Input Methods"
        dst="$dir/Kizuki.app"
        new="$dir/.Kizuki.app.new"

        if /usr/bin/diff -rq "$src" "$dst" >/dev/null 2>&1; then
          return 0
        fi
        [ -d "$dst" ] || first=1
        uid=$(/usr/bin/id -u "$user") || return 1

        as_user() {
          /bin/launchctl asuser "$uid" /usr/bin/sudo -u "$user" --set-home "$@"
        }
        # The store copy is read-only, which would keep the user from replacing it later.
        as_user /bin/mkdir -p "$dir" &&
          as_user /bin/rm -rf "$new" &&
          as_user /usr/bin/ditto "$src" "$new" &&
          as_user /bin/chmod -R u+w "$new" &&
          as_user /bin/rm -rf "$dst" &&
          as_user /bin/mv "$new" "$dst" || return 1

        as_user "$dst/Contents/MacOS/Kizuki" register ||
          echo "kizuki: register failed; run '$dst/Contents/MacOS/Kizuki' register after logging in" >&2
        if [ -n "$first" ]; then
          as_user "$dst/Contents/MacOS/Kizuki" enable ||
            echo "kizuki: enable failed; add Kizuki in System Settings > Keyboard > Input Sources" >&2
          echo "kizuki: log out and back in to start using it" >&2
        fi
        # The system launches it again on the next input.
        /usr/bin/pkill -x -U "$uid" Kizuki || true
        echo "kizuki: installed $dst" >&2
      }
      kizuki_install || echo "kizuki: install failed" >&2
    '';
  };
}

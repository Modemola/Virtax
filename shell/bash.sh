# Already's marks for bash, read after the person's own settings. Used as: bash --rcfile /.already/bash.sh -i
for __already_file in /etc/bash.bashrc ~/.bashrc; do
    [ -r "$__already_file" ] && . "$__already_file"
done
unset __already_file
__already_n=${__already_n:-0}
echo $$ >| "${ALREADY_DIR:-/.already}/shell"

# How the last command ended, before other prompt programs run.
__already_first() { __already_status=$?; return $__already_status; }
# Before each prompt: the last command ended, and the prompt has a number. Runs last, as a prompt program may set PS1.
__already_prompt() {
    local status=$?
    status=${__already_status:-$status}
    unset __already_status
    printf '\e]133;D;%s\a' "$status"
    __already_n=$((__already_n + 1))
    [ $__already_n != 1 ] || __already_past
    case $PS1 in
    *']133;B;'*) ;;
    *) PS1=$PS1'\[\e]133;B;${__already_n}\a\]' ;;
    esac
    return "$status"
}
if [[ $(declare -p PROMPT_COMMAND 2>/dev/null) == 'declare -a'* ]]; then
    PROMPT_COMMAND=(__already_first "${PROMPT_COMMAND[@]}" __already_prompt)
else
    PROMPT_COMMAND=__already_first$'\n'${PROMPT_COMMAND:+$PROMPT_COMMAND$'\n'}__already_prompt
fi
# At the first prompt, once: what the shell remembers of earlier sessions, so that guessing need not begin at nothing.
__already_past() {
    local past
    past=$(fc -ln -500 2>/dev/null) || return 0
    past=${past//[$'\a\e']/}
    [ ${#past} -le 15000 ] || past=${past: -15000}
    [ -z "$past" ] || printf '\e]7770;%s\a' "$past"
}
# After a whole command is read, before it runs.
PS0='\e]133;C;${__already_n}\a'"$PS0"

# Runs what an agent asked for, which is written down beside this file: in a shell of its own, so that an `exit` in it ends
# only that, and with nothing to read. Where it ends up is where the next begins.
__already_ask() {
    local at=${ALREADY_DIR:-/.already} status
    rm -f "$at/cwd"
    TERM=dumb NO_COLOR=1 PAGER=cat GIT_PAGER=cat AT=$at \
        bash -c 'trap "pwd > \"$AT/cwd\"" EXIT; eval "$(cat "$AT/command")"' bash </dev/null
    status=$?
    [ ! -s "$at/cwd" ] || CDPATH= cd -- "$(cat "$at/cwd")" 2>/dev/null
    return $status
}

# The private keys: say the line, and empty it. Builtins alone, so that asking changes nothing.
# A bell or an escape in the line would end what is said of it too early: another sign stands for it, which no guess has.
__already_say() { printf '\e]7771;%s;%s\a' "$__already_n" "${READLINE_LINE//[$'\a\e']/$'\x01'}"; }
__already_clear() { READLINE_LINE='' READLINE_POINT=0; }
# The third ends a history search and does nothing else (it sets the mark where the cursor is).
for __already_map in emacs vi-insert vi-command; do
    bind -m "$__already_map" -x '"\e[7771~": __already_say'
    bind -m "$__already_map" -x '"\e[7772~": __already_clear'
    bind -m "$__already_map" '"\e[7773~": set-mark'
done
unset __already_map

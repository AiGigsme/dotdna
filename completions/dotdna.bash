# bash completion for dotdna — source this file or drop it in
# your bash-completion completions directory.
_dotdna() {
    local cur prev
    COMPREPLY=()
    cur="${COMP_WORDS[COMP_CWORD]}"
    prev="${COMP_WORDS[COMP_CWORD-1]}"
    local cmds="demo serve manager report verify watch alert-test help --help -h"
    if [[ "${COMP_CWORD}" -eq 1 ]]; then
        COMPREPLY=( $(compgen -W "${cmds}" -- "${cur}") )
        return 0
    fi
    case "${COMP_WORDS[1]}" in
        watch)
            if [[ "${prev}" == "--budget" || "${prev}" == "--actor" || "${prev}" == "--stop-cmd" ]]; then
                return 0
            fi
            COMPREPLY=( $(compgen -W "--from-start --budget --actor --stop-cmd" -- "${cur}") )
            ;;
        report|verify)
            COMPREPLY=( $(compgen -f -- "${cur}") )
            ;;
    esac
    return 0
}
complete -F _dotdna dotdna

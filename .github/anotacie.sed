# Zmení chyby prekladača a skúšok na anotácie GitHubu, viditeľné priamo pri zmene bez celého
# výpisu. Použitie: príkaz 2>&1 | sed -E -f .github/anotacie.sed

# skúška: „thread 'názov' (číslo) panicked at súbor:riadok:stĺpec:“ a na ďalšom riadku dôvod
/^thread '.*panicked at /{
  N
  s/^thread '([^']*)'.*panicked at ([^:\n]+):([0-9]+):([0-9]+):\n(.*)$/::error file=\2,line=\3,col=\4::skúška \1: \5/
  b
}
# prekladač a clippy v krátkom tvare (--message-format=short)
s/^([^: ]+):([0-9]+):([0-9]+): (error|warning)(\[[^]]*\])?: (.*)$/::error file=\1,line=\2,col=\3::\6 \5/
# cargo fmt --check
s/^Diff in (.*[/\\])?((app|crates|xtask)[/\\][^:]*):([0-9]+):?$/::error file=\2,line=\4::súbor nie je upravený príkazom cargo fmt/
# linker Windows
s/^.*(error LNK[0-9]+.*)$/::error::\1/
# ostatné chyby carga
s/^(error.*)$/::error::\1/

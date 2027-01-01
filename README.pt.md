<p align="center"><img src="brand/Livy.png" width="128" alt="Livy, uma esfera partida por uma linha diagonal"></p>
<h1 align="center">Livy</h1>
<p align="center">Um browser leve para Windows, escrito em Rust.<br>Feito para quem deixa demasiados separadores abertos.</p>
<p align="center">
<a href="https://github.com/RuiRafael11/livy/releases/latest"><b>Transferir</b></a> ·
<a href="docs/BENCHMARKS.md">Medições (em inglês)</a> ·
<a href="README.md">English</a> ·
<a href="LICENSE">Licença MIT</a>
</p>

![Página inicial do Livy](docs/home.png)

> [!WARNING]
> **O Livy é experimental.** Não teve auditoria de segurança profissional e o executável não está assinado.
> Não o uses para o banco nem para outras contas sensíveis.

## Comparação

Medido a 27 de dezembro de 2026 num só PC (Core i5-12400F, 32 GB de RAM, Windows 11). Todos os browsers
tinham perfil novo, definições de origem e nenhuma extensão, e abriram os mesmos endereços.

| | Livy 0.3 | Brave 159 | Chrome 159 | Edge 159 |
|---|---:|---:|---:|---:|
| RAM, 40 separadores simples | **145 MiB** | 711 MiB | 755 MiB | 812 MiB |
| RAM, 10 sites reais | **798 MiB** | 1264 MiB | 1399 MiB | 1350 MiB |
| RAM, os mesmos sites após 11 minutos | **506 MiB** | 1553 MiB | 1480 MiB | 1291 MiB |
| Do arranque à página carregada | 553 ms | 441 ms | **313 ms** | 353 ms |

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/ram-10-sites-dark.svg"><img src="docs/ram-10-sites-light.svg" alt="RAM com 10 sites reais: Livy 798 MiB, Brave 1264, Chrome 1399, Edge 1350"></picture>

**De onde vem a diferença.** O Livy usa um motor da mesma família Chromium. Poupa memória porque liberta
muito mais cedo as páginas em segundo plano. Um separador libertado mantém o endereço, o histórico e a
posição, mas **volta a carregar quando regressas**. Os outros mantiveram mais páginas prontas, por isso
voltar a um separador pode ser mais rápido neles. O Chrome, o Edge e o Brave também têm opções de poupança
de memória, que estes testes com definições de origem não afinaram.

Estes valores são da versão 0.3. As listas maiores da 0.5 acrescentaram cerca de 10 MiB com 40 separadores simples. No
mesmo PC e nesse teste, a 0.6 usa cerca de 10 MiB a menos do que a 0.5 (mediana de três medições: 123 e 132 MiB, com
`bench/memory.py`, que não usa o método da tabela acima).

O método, todas as medições e os limites estão em [BENCHMARKS.md](docs/BENCHMARKS.md).

## O que tem e o que não tem

| | Livy | Brave | Chrome |
|---|---|---|---|
| Bloqueio de anúncios e rastreio incluído | Sim, motor do Brave com listas EasyList, uBlock Origin e AdGuard | Sim, mais completo | Não |
| Atualização automática das listas | Sim, diária | Sim | Não se aplica |
| Extensões | Pastas Manifest V3 descompactadas, suporte parcial | Chrome Web Store | Chrome Web Store |
| Sincronização | Não | Sim | Sim |
| Navegação privada | Separadores privados | Janelas privadas | Janelas privadas |
| Palavras-passe guardadas | Opcional, desligado de origem, sem lista para as gerir | Sim | Sim |
| Aviso de sites perigosos | Sim, Microsoft SmartScreen | Sim | Sim |
| Atualização automática do browser | Não, só avisa que há uma versão nova | Sim | Sim |
| Sistemas | Windows | Computador e telemóvel | Computador e telemóvel |
| Transferência | 7 MB, usa o motor já incluído no Windows 11 | Inclui o seu motor | Inclui o seu motor |

Podes silenciar um separador no próprio separador (ou com Ctrl+M), mudar-lhe a ordem, arrastá-lo para uma janela própria
em qualquer ponto do ecrã e largá-lo na barra de outra janela do Livy. A página continua a funcionar enquanto muda.

Carrega com o botão direito num separador para o pôr num grupo com nome e cor. Um clique no nome fecha o grupo, outro
volta a abri-lo no mesmo sítio. Quando os separadores não cabem, a fila desliza com as setas ou com a roda do rato.

No Windows 11 22H2 ou mais recente a janela é translúcida. Nas versões anteriores tem uma cor sólida.

O bloqueio inclui o YouTube, mas os sites mudam e pode aparecer algum anúncio até as listas serem atualizadas. Alguns
sites deixam um espaço vazio ou pedem para desligar o bloqueio.

## Para agentes de IA

Duas ferramentas separadas e experimentais leem páginas para agentes com menos tokens. O Livy não precisa delas.

- [`tools/agent`](tools/agent/README.md): um script em Python que pesquisa lojas e classificados através do Livy.
- [`tools/agent/blood`](tools/agent/blood/README.md): uma linha de comandos e servidor MCP em Rust que lê páginas públicas
  com o Blood Browser, que se transfere à parte.

## Instalar

1. Transfere `Livy.exe` da [versão mais recente](https://github.com/RuiRafael11/livy/releases/latest).
2. Compara com o SHA-256 das notas da versão: `Get-FileHash Livy.exe`
3. Abre-o. Não há instalador. O Windows pode avisar que o editor é desconhecido, porque o ficheiro não está assinado.

## Privacidade

O Livy não tem telemetria própria. Favoritos, definições, endereços abertos e histórico ficam em texto simples em
`%LOCALAPPDATA%\Livy`. No escudo podes desligar o histórico e a reposição da sessão, e apagar os dados dos sites.
Os separadores privados não são escritos nestes ficheiros.

O Livy contacta estes serviços, e cada um pode ser desligado no escudo:

- **Microsoft SmartScreen**: recebe endereços para os verificar.
- **easylist.to, ublockorigin.github.io, filters.adtidy.org, raw.githubusercontent.com e api.github.com**: cerca de uma
  vez por dia, para as listas de bloqueio e o número da última versão.

Os scripts que param os anúncios nos vídeos correm dentro das páginas. O Livy só aceita o ficheiro exato para que foi
feito, verificado por SHA-256.

O WebView2 tem as suas próprias comunicações com a Microsoft.

O [README em inglês](README.md) explica os atalhos, a libertação de separadores e a compilação.

## Licença

O código do Livy é [MIT](LICENSE). As listas de bloqueio e as bibliotecas Rust mantêm
[as suas licenças](THIRD_PARTY.md). Sem afiliação ao Brave, à Google, à Microsoft, ao uBlock Origin, ao AdGuard ou aos autores da EasyList.

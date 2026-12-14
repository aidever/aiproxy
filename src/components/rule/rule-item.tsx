import { styled, Box, Typography } from '@mui/material'
import { Rule } from 'tauri-plugin-mihomo-api'

const Item = styled(Box)(({ theme }) => ({
  display: 'flex',
  padding: '4px 16px',
  color: theme.palette.text.primary,
}))

const COLOR = [
  'primary',
  'secondary',
  'info.main',
  'warning.main',
  'success.main',
]

interface Props {
  value: Rule
  lineNo: number
}

const parseColor = (text: string) => {
  if (text === 'REJECT' || text === 'REJECT-DROP') return 'error.main'
  if (text === 'DIRECT') return 'text.primary'

  let sum = 0
  for (let i = 0; i < text.length; i++) {
    sum += text.charCodeAt(i)
  }
  return COLOR[sum % COLOR.length]
}

const RuleItem = (props: Props) => {
  const { value, lineNo } = props

  return (
    <Item
      sx={{
        borderBottom: '1px solid var(--divider-color, rgba(127,127,127,.14))',
        '@media (max-width:480px)': { px: 1.25, py: 0.875 },
      }}
    >
      <Typography
        color="text.secondary"
        variant="body2"
        sx={{
          lineHeight: 2,
          minWidth: { xs: 20, sm: 30 },
          mr: { xs: 1.25, sm: 2.25 },
          textAlign: 'center',
        }}
      >
        {lineNo}
      </Typography>

      <Box sx={{ userSelect: 'text', minWidth: 0, overflowWrap: 'anywhere' }}>
        <Typography component="h6" variant="subtitle1" color="text.primary">
          {value.payload || '-'}
        </Typography>

        <Box
          sx={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'baseline',
            columnGap: { xs: 1.5, sm: 3 },
            rowGap: 0.25,
          }}
        >
          <Typography
            component="span"
            variant="body2"
            color="text.secondary"
            sx={{ minWidth: { xs: 0, sm: 120 } }}
          >
            {typeof value.type === 'string' ? value.type : value.type.Unknown}
          </Typography>

          <Typography
            component="span"
            variant="body2"
            color={parseColor(value.proxy)}
          >
            {value.proxy}
          </Typography>
        </Box>
      </Box>
    </Item>
  )
}

export default RuleItem
